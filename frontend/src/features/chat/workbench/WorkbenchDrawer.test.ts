import { describe, expect, it } from "vitest";
import { appendCollectionTab, parseCfg } from "./WorkbenchDrawer";

describe("workbench scene config", () => {
  it("preserves native multi-scene navigation state", () => {
    const config = parseCfg(JSON.stringify({
      environment: "cheers-code-project",
      bindings: { "dev/plan.yaml": "builtin:kanban" },
      scene_state: {
        version: 1,
        order: ["cheers-code-project", "cheers-research-lab"],
        titles: {
          "cheers-code-project": "Code project",
          "cheers-research-lab": "Research lab",
        },
        items: {
          "cheers-code-project": ["dev/plan.yaml"],
          "cheers-research-lab": ["lab/experiments.yaml"],
        },
      },
    }));

    expect(config.scene_state?.order).toEqual([
      "cheers-code-project",
      "cheers-research-lab",
    ]);
    expect(config.scene_state?.items["cheers-code-project"]).toEqual(["dev/plan.yaml"]);
  });
});

describe("appendCollectionTab", () => {
  it("appends a Tab while preserving the latest Collection state", () => {
    const state = {
      version: 1 as const,
      order: ["project", "research"],
      titles: { project: "Project", research: "Research" },
      items: { project: ["plan.md"], research: ["paper.md"] },
    };
    expect(appendCollectionTab(state, "project", "notes.md")).toEqual({
      ...state,
      items: { project: ["plan.md", "notes.md"], research: ["paper.md"] },
    });
  });

  it("does not duplicate a Tab", () => {
    const state = { version: 1 as const, order: ["project"], titles: {}, items: { project: ["plan.md"] } };
    expect(appendCollectionTab(state, "project", "plan.md")).toBe(state);
  });
});
