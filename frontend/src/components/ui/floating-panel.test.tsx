import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { FloatingPanel, floatingPanelNavigationBudget } from "./floating-panel";
import { ManagedPanelProvider, type ManagedPanel } from "./managed-panel";
import { DropdownSelect } from "./dropdown-select";

// FloatingPanel became the host for the Workbench and ViewBoard drawers, which used to
// hand-roll their own shells. Those two need three things the other callers never did,
// and each one is a way the migration could silently regress:
//
//   open       — a CLOSED panel must stay MOUNTED (the Workbench's file tree and the
//                ViewBoard's visited tabs are body state that must survive a close).
//                Conditional rendering, which every other caller uses, would lose it.
//   collapsed  — controlled, because useChannelInstruments owns the ViewBoard's flag.
//   dropTarget — the Workbench accepts a dropped .cheers-extension on the whole panel.
//
// The repo has no jsdom/RTL, so these are SSR-markup assertions: they verify what is
// rendered, not what happens on click. That is enough for the regressions above —
// "state survives" IS "the children are still in the tree" — but a click-driven test
// of the controlled toggle would need a DOM and is not covered here.

function render(ui: React.ReactElement): string {
  return renderToStaticMarkup(ui);
}

/** The ROOT element's class list. Asserting against whole markup is a trap: child
 *  controls carry `max-md:hidden`, so a naive /hidden/ match passes either way. */
function rootClasses(markup: string): string[] {
  const match = /^<div[^>]*\sclass="([^"]*)"/.exec(markup);
  if (!match) throw new Error("no root class attribute in markup");
  return match[1].split(/\s+/);
}

describe("FloatingPanel visibility", () => {
  it("keeps a closed panel's children mounted", () => {
    const markup = render(
      <FloatingPanel title="Workbench" onClose={() => {}} storageKey="t.closed" open={false}>
        <p>tree-state</p>
      </FloatingPanel>
    );

    // The point of `open` over conditional rendering: the body is still there.
    expect(markup).toContain("tree-state");
  });

  it("hides a closed panel with a display class that beats the base `flex`", () => {
    const closed = render(
      <FloatingPanel title="Workbench" onClose={() => {}} storageKey="t.a" open={false}>
        <p>body</p>
      </FloatingPanel>
    );
    const open = render(
      <FloatingPanel title="Workbench" onClose={() => {}} storageKey="t.b" open>
        <p>body</p>
      </FloatingPanel>
    );

    // cn() is tailwind-merge and display is last-wins, so `hidden` has to survive the
    // merge against the base `flex`. If it were ordered earlier it would be dropped
    // and a closed panel would render visible.
    expect(rootClasses(closed)).toContain("hidden");
    expect(rootClasses(closed)).not.toContain("flex");
    expect(rootClasses(open)).not.toContain("hidden");
    expect(rootClasses(open)).toContain("flex");
  });

  it("re-asserts flex on mobile so the closed sheet keeps its column layout", () => {
    const markup = render(
      <FloatingPanel title="Workbench" onClose={() => {}} storageKey="t.m" open={false}>
        <p>body</p>
      </FloatingPanel>
    );

    expect(rootClasses(markup)).toContain("max-md:flex");
    expect(rootClasses(markup)).toContain("max-md:opacity-0");
    expect(rootClasses(markup)).toContain("max-md:pointer-events-none");
  });

  it("defaults to open, so existing callers are unaffected", () => {
    const markup = render(
      <FloatingPanel title="Files" onClose={() => {}} storageKey="t.default">
        <p>body</p>
      </FloatingPanel>
    );

    expect(rootClasses(markup)).not.toContain("hidden");
    expect(markup).toContain("body");
  });

  it("renders an empty panel through the shared EmptyState component", () => {
    const markup = render(
      <FloatingPanel
        title="Files"
        onClose={() => {}}
        storageKey="t.empty"
        emptyState={{ title: "No files yet", hint: "Upload a file to get started." }}
      >
        <div>stale child content</div>
      </FloatingPanel>,
    );

    expect(markup).toContain("No files yet");
    expect(markup).not.toContain("Upload a file to get started.");
    expect(markup).toContain('data-managed-tooltip="true"');
    expect(markup).not.toContain("lucide-info");
    expect(markup).not.toContain("stale child content");
  });
});

describe("FloatingPanel managed full screen", () => {
  const managed = (expanded: boolean): ManagedPanel => ({
    floating: false,
    canFloat: true,
    expanded,
    canExpand: true,
    toFront: () => {},
    visible: true,
    style: {},
    toggleFloating: () => {},
    toggleExpanded: () => {},
    dragProps: { onPointerDown: () => {}, style: {} },
    resizeProps: { onPointerDown: () => {}, style: {} },
  });

  it("keeps header free of full-screen expand/collapse buttons", () => {
    const collapsed = render(
      <ManagedPanelProvider resolve={() => managed(false)}>
        <FloatingPanel title="Workbench" spawnKind="workbench" onClose={() => {}} storageKey="t.fullscreen">
          <p>workspace</p>
        </FloatingPanel>
      </ManagedPanelProvider>,
    );
    const expanded = render(
      <ManagedPanelProvider resolve={() => managed(true)}>
        <FloatingPanel title="Workbench" spawnKind="workbench" onClose={() => {}} storageKey="t.fullscreen-expanded">
          <p>workspace</p>
        </FloatingPanel>
      </ManagedPanelProvider>,
    );

    expect(collapsed).not.toContain('aria-label="Expand panel to full screen"');
    expect(expanded).not.toContain('aria-label="Exit full screen"');
  });
});

describe("FloatingPanel collapse", () => {
  it("renders the summary instead of the body when controlled-collapsed", () => {
    const markup = render(
      <FloatingPanel
        title="ViewBoard"
        onClose={() => {}}
        storageKey="t.collapsed"
        collapsed
        onToggleCollapsed={() => {}}
        collapsedSummary={() => <p>glance</p>}
      >
        <p>full-board</p>
      </FloatingPanel>
    );

    expect(markup).toContain("glance");
    expect(markup).not.toContain("full-board");
  });

  it("renders the body when controlled-expanded, whatever the persisted flag says", () => {
    // The controlled value must win outright: the ViewBoard's flag lives in
    // useChannelInstruments, and a stale internal copy would fight it.
    const markup = render(
      <FloatingPanel
        title="ViewBoard"
        onClose={() => {}}
        storageKey="t.expanded"
        collapsed={false}
        onToggleCollapsed={() => {}}
        collapsedSummary={() => <p>glance</p>}
      >
        <p>full-board</p>
      </FloatingPanel>
    );

    expect(markup).toContain("full-board");
    expect(markup).not.toContain("glance");
  });

  it("hides panel chrome actions while collapsed", () => {
    const markup = render(
      <FloatingPanel
        title="Workbench"
        onClose={() => {}}
        storageKey="t.hx"
        collapsed
        onToggleCollapsed={() => {}}
        panelActions={[{ id: "toolbar", label: "Toolbar", control: <span>toolbar</span> }]}
        collapsedSummary={() => <p>glance</p>}
      >
        <p>body</p>
      </FloatingPanel>
    );

    // The drawers used to guard every toolbar control with `!minimized` by hand.
    expect(markup).not.toContain("toolbar");
  });
});

describe("FloatingPanel drop target", () => {
  it("paints the highlight only while active", () => {
    const inactive = render(
      <FloatingPanel
        title="Workbench"
        onClose={() => {}}
        storageKey="t.d1"
        dropTarget={{ active: false, onDrop: () => {}, onDragOver: () => {}, onDragLeave: () => {} }}
      >
        <p>body</p>
      </FloatingPanel>
    );
    const active = render(
      <FloatingPanel
        title="Workbench"
        onClose={() => {}}
        storageKey="t.d2"
        dropTarget={{ active: true, onDrop: () => {}, onDragOver: () => {}, onDragLeave: () => {} }}
      >
        <p>body</p>
      </FloatingPanel>
    );

    expect(rootClasses(inactive)).not.toContain("ring-amber-500/60");
    expect(rootClasses(active)).toContain("ring-amber-500/60");
  });
});

describe("FloatingPanel window chrome", () => {
  it("budgets navigation after subtracting the measured fixed action island", () => {
    expect(floatingPanelNavigationBudget(420, 60, 112)).toBe(224);
    expect(floatingPanelNavigationBudget(60, 40)).toBe(28);
  });

  it("remains interactive inside the pointer-transparent desktop canvas", () => {
    const markup = render(
      <FloatingPanel title="Workbench" onClose={() => {}} storageKey="t.canvas">
        <p>body</p>
      </FloatingPanel>
    );

    expect(rootClasses(markup)).toContain("pointer-events-auto");
    expect(markup).toContain('data-floating-panel=""');
    expect(markup).toContain('data-floating-panel-handle=""');
    expect(markup).toContain('data-floating-panel-drag-strip=""');
    expect(markup).toContain("cursor-grab");
  });

  it("makes desktop content fill the complete panel client rect", () => {
    const markup = render(
      <FloatingPanel title="Workbench" onClose={() => {}} storageKey="t.content">
        <p>full-size-content</p>
      </FloatingPanel>
    );

    expect(markup).toContain('data-floating-panel-content=""');
    expect(markup).toContain("md:absolute");
    expect(markup).toContain("md:inset-0");
    expect(markup).toContain("full-size-content");
  });

  it("renders title, primary navigation, and actions as independent desktop islands", () => {
    const markup = render(
      <FloatingPanel
        title="Remote workspace"
        onClose={() => {}}
        storageKey="t.chrome"
        chromeTitle="Annotations · 0"
        primaryNavigation={{
          ariaLabel: "Workspace views",
          items: [
            { id: "files", label: "Files", selected: true },
            { id: "changes", label: "Changes" },
            { id: "history", label: "History" },
          ],
        }}
        panelActions={[{ id: "refresh", label: "Refresh", control: <span>Refresh</span> }]}
      >
        <p>workspace</p>
      </FloatingPanel>
    );

    expect(markup).toContain('data-floating-panel-title=""');
    expect(markup).toContain("Annotations · 0");
    expect(markup).toContain('data-floating-panel-navigation=""');
    expect(markup).toContain('data-floating-panel-actions=""');
    expect(markup).toContain("Files");
    expect(markup).toContain("Changes");
    expect(markup).toContain("History");
    expect(markup).toContain("Refresh");
    expect(markup).not.toContain("Fit to content");
    expect(markup).not.toContain("Minimize panel");
    expect(markup).toContain("Close panel");
  });

  it("keeps primary navigation and panel context in one desktop chrome row", () => {
    const markup = render(
      <FloatingPanel
        title="Remote workspace"
        onClose={() => {}}
        storageKey="t.context"
        primaryNavigation={{
          ariaLabel: "Workspace views",
          items: [
            { id: "files", label: "Files", selected: true },
            { id: "changes", label: "Changes" },
          ],
        }}
        panelContext={(
          <DropdownSelect
            ariaLabel="Select a bot"
            label="Bot"
            value="bot"
            options={[{ value: "bot", label: "Bot" }]}
            onSelect={() => {}}
          />
        )}
      >
        <p>workspace-content</p>
      </FloatingPanel>
    );

    const navigationIndex = markup.indexOf('data-floating-panel-navigation=""');
    const primaryIndex = markup.indexOf('data-floating-panel-primary-navigation=""');
    const contextIndex = markup.indexOf('data-floating-panel-context=""');
    const contentIndex = markup.indexOf('data-floating-panel-content=""');
    expect(navigationIndex).toBeGreaterThan(-1);
    expect(primaryIndex).toBeGreaterThan(navigationIndex);
    expect(contextIndex).toBeGreaterThan(primaryIndex);
    expect(contentIndex).toBeGreaterThan(contextIndex);
    expect(markup).toContain("whitespace-nowrap");
    // Both islands and all controls stay on one line; navigation receives the width
    // left after the fixed action island is measured.
    expect(markup).not.toContain("w-0 overflow-hidden");
    expect(markup.slice(0, contentIndex)).toContain("flex-nowrap");
    expect(markup.slice(0, contentIndex)).toContain("overflow-hidden");
    // A fixed offset in the CHROME would mean a second stacked row. On the content
    // element the offset means the opposite — the body clearing the chrome band — so the
    // assertion has to name where it looks, not just whether the string is present.
    // The band is now MEASURED rather than a fixed 3rem, because a wrapping chrome row
    // has no constant height (frontend/DESIGN.md, "Panel button groups").
    expect(markup.slice(0, contentIndex)).not.toContain("top-12");
    expect(markup.slice(contentIndex)).toContain("md:top-(--floating-panel-chrome-top)");
    expect(markup).toContain("--floating-panel-chrome-top");
    expect(markup).toContain("--floating-panel-safe-top");
    expect(markup).toContain("--floating-panel-safe-top:3.5rem");
    expect(markup).toContain("workspace-content");
    const contextStart = markup.indexOf('data-floating-panel-context=""');
    const contextEnd = markup.indexOf('data-floating-panel-actions=""');
    expect(contextStart).toBeGreaterThan(-1);
    expect(contextEnd).toBeGreaterThan(contextStart);
    expect(markup.slice(contextStart, contextEnd)).toContain('data-control-size="compact"');
  });

  it("keeps floating chrome in the corners and off the content", () => {
    // Two rules, one cause. The chrome used to put three islands on one edge with the
    // navigation CENTERED between the title and the actions, over a body that started at
    // y=0. So the middle island was squeezed until it slid under a neighbour, and every
    // panel lost its first row to the islands — a table its column headers, a file
    // browser its path and controls — at exactly the moment the pointer was over the
    // panel and the chrome faded in.
    const markup = renderToStaticMarkup(
      <FloatingPanel
        title="Workbench"
        open
        onClose={() => {}}
        storageKey="t.corners"
        primaryNavigation={{
          ariaLabel: "Scenes",
          items: [{ id: "a", label: "Alpha", selected: true }, { id: "b", label: "Beta" }],
        }}
      >
        <p>panel-content</p>
      </FloatingPanel>
    );

    const contentIndex = markup.indexOf('data-floating-panel-content=""');
    // Just the islands: `left-1/2` also appears on the panel ROOT, which is where the
    // window sits on screen and has nothing to do with where its chrome sits inside it.
    const chrome = markup.slice(markup.indexOf('data-floating-panel-title=""'), contentIndex);
    const content = markup.slice(contentIndex);

    // No island is centred: a centre cluster has no width of its own, because the two
    // sides claim theirs first.
    expect(chrome).not.toContain("left-1/2");
    expect(chrome).not.toContain("-translate-x-1/2");
    // The left island no longer needs a percentage cap to stay a corner. The chrome row
    // spans both edges and justifies its groups apart, so the actions group claims its
    // own width and the navigation cannot stretch underneath it. Fixed percentage slots
    // are now forbidden outright (frontend/DESIGN.md, "Panel button groups").
    expect(markup.slice(0, contentIndex)).not.toContain("45%");
    expect(markup.slice(0, contentIndex)).toContain("justify-between");
    // Both top islands anchor to their own corner.
    // The chrome is now ONE row spanning both edges instead of two separately anchored
    // islands, and its groups are pushed apart — which is what keeps the navigation out
    // from under the actions now that no percentage cap does it.
    expect(markup.slice(0, contentIndex)).toContain("inset-x-0 top-0");
    expect(chrome).toContain("ml-auto");
    // The body starts below the chrome band rather than underneath it.
    expect(content).toContain("md:top-(--floating-panel-chrome-top)");
    expect(content).not.toContain("md:inset-0");

    // Just the top-LEFT island: from where the toolbar opens to where the actions island starts.
    const actionsIndex = markup.indexOf('data-floating-panel-actions=""');
    const toolbarIndex = markup.indexOf('data-panel-toolbar=""');
    const leftIsland = markup.slice(toolbarIndex, actionsIndex);

    // No duplicate floating box surfaces in the header.
    expect(leftIsland).toContain('data-floating-panel-navigation=""');

    // No panel NAME in the expanded desktop chrome: the mark and the lit tab identify it,
    // and an uppercase tracked word was the widest thing in that corner while being the
    // one thing you never click. It stays where it IS the only identity — the collapsed
    // pill and the mobile header, which is why this looks at the island and not the
    // whole markup.
    expect(leftIsland).not.toContain("tracking-section");
    // Gone from the DISPLAY, not from the accessibility tree: the grip still announces
    // which panel it moves.
    expect(leftIsland).toContain('aria-label="Workbench — drag to move"');

    const actionsCluster = markup.slice(actionsIndex, contentIndex);
    const windowControlsIndex = actionsCluster.indexOf('data-floating-panel-window-controls=""');
    expect(windowControlsIndex).toBeGreaterThan(0);
    expect(actionsCluster.slice(0, windowControlsIndex)).not.toContain('aria-label="Close panel"');
    expect(actionsCluster.slice(windowControlsIndex)).toContain('aria-label="Close panel"');
  });
});

describe("FloatingPanel chrome density", () => {
  // Both islands sit on one row (`left-2 right-2 top-2`, `items-start`), so a
  // difference in control size shows up directly as a ragged band: the tops line
  // up and the bottoms do not. The band therefore owns ONE size, and everything
  // in it — including navigation a feature portals up — resolves through it.
  it("renders both chrome islands at the same control height", () => {
    const markup = render(
      <FloatingPanel
        title="Workbench"
        onClose={() => {}}
        storageKey="t.density"
        primaryNavigation={{
          ariaLabel: "Collections",
          items: [
            { id: "code", label: "Code project", selected: true, onSelect: () => {} },
            { id: "tasks", label: "Tasks", onSelect: () => {} },
          ],
        }}
      >
        <p>body</p>
      </FloatingPanel>
    );

    const actionsIndex = markup.indexOf('data-floating-panel-actions=""');
    const chromeStart = markup.indexOf('data-panel-toolbar=""');
    const navIsland = markup.slice(chromeStart, actionsIndex);
    const actionsIsland = markup.slice(actionsIndex);

    // Every control resolves its own size and stamps it, so read that rather than
    // a height class — the grip's hardcoded h-7 would mask a regular-sized button.
    // Note AdaptiveControlGroup currently pins "compact" itself instead of reading
    // the provider, so this locks the invariant rather than exercising the band;
    // the case that actually drifted was portaled content picking its own size,
    // which FloatingPanelNavigationPortal now wraps in the band's provider.
    const sizesIn = (html: string) =>
      new Set([...html.matchAll(/data-control-size="(\w+)"/g)].map((m) => m[1]));

    expect(sizesIn(navIsland)).toEqual(new Set(["compact"]));
    expect(sizesIn(actionsIsland)).toEqual(new Set(["compact"]));
  });

  it("keeps toolbar and content in normal flow when autoFit is enabled so h-auto never collapses to 0", () => {
    const markup = render(
      <FloatingPanel title="Record" onClose={() => {}} storageKey="t.autofit" autoFit>
        <p>body</p>
      </FloatingPanel>
    );

    const toolbarStart = markup.indexOf('data-panel-toolbar=""');
    const toolbarEnd = markup.indexOf(">", toolbarStart);
    const toolbarTag = markup.slice(toolbarStart, toolbarEnd);

    const contentStart = markup.indexOf('data-floating-panel-content=""');
    const contentEnd = markup.indexOf(">", contentStart);
    const contentTag = markup.slice(contentStart, contentEnd);

    expect(toolbarTag).toContain("relative");
    expect(toolbarTag).not.toContain("absolute");
    expect(contentTag).toContain("relative");
    expect(contentTag).not.toContain("md:absolute");
  });
});
