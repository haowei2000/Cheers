import { describe, expect, it } from "vitest";
import { parse } from "yaml";
import { parseCanvas } from "../workbench/canvas/document";
import { EMPTY_CANVAS, artifactPathFor, canvasPathFor, isTextUploadFile } from "./newCanvas";

describe("new canvas", () => {
  it("files a bare name under canvases/ with the canvas suffix", () => {
    expect(canvasPathFor(" roadmap ")).toBe("canvases/roadmap.canvas.yaml");
    expect(canvasPathFor("roadmap.canvas.json")).toBe("canvases/roadmap.canvas.json");
  });

  it("keeps a folder the person typed", () => {
    expect(canvasPathFor("plans/q4")).toBe("plans/q4.canvas.yaml");
    expect(canvasPathFor("/plans/q4.canvas.yml")).toBe("plans/q4.canvas.yml");
  });

  it("refuses a name with no file in it", () => {
    expect(canvasPathFor("   ")).toBeNull();
    expect(canvasPathFor("plans/")).toBeNull();
  });

  it("starts as a canvas the canvas view accepts", () => {
    expect(parseCanvas(parse(EMPTY_CANVAS))).toMatchObject({ nodes: [], edges: [] });
  });

  it("creates plain files when an explicit non-canvas extension is provided", () => {
    expect(artifactPathFor("test.md")).toEqual({ path: "test.md", isCanvas: false, initialContent: "" });
    expect(artifactPathFor("test.md", "docs")).toEqual({ path: "docs/test.md", isCanvas: false, initialContent: "" });
    expect(artifactPathFor("roadmap")).toEqual({ path: "canvases/roadmap.canvas.yaml", isCanvas: true, initialContent: EMPTY_CANVAS });
    expect(artifactPathFor("plan.canvas.json")).toEqual({ path: "canvases/plan.canvas.json", isCanvas: true, initialContent: EMPTY_CANVAS });
  });

  it("detects text upload files for drag-and-drop", () => {
    expect(isTextUploadFile({ name: "notes.md", type: "" })).toBe(true);
    expect(isTextUploadFile({ name: "data.json", type: "application/json" })).toBe(true);
    expect(isTextUploadFile({ name: "photo.png", type: "image/png" })).toBe(false);
    expect(isTextUploadFile({ name: "archive.zip", type: "application/zip" })).toBe(false);
  });
});
