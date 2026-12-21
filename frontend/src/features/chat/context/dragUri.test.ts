import { describe, expect, it } from "vitest";
import { CHEERS_CONTEXT_MIME, hasCheersDragData, readCheersDragItem } from "./dragUri";

function mockTransfer(entries: Record<string, string>): DataTransfer {
  return {
    types: Object.keys(entries),
    getData: (type: string) => entries[type] ?? "",
  } as unknown as DataTransfer;
}

describe("dragUri", () => {
  it("detects Cheers context drag payloads", () => {
    expect(hasCheersDragData(mockTransfer({ [CHEERS_CONTEXT_MIME]: "{}" }))).toBe(true);
    expect(hasCheersDragData(mockTransfer({ "text/plain": "hello" }))).toBe(false);
  });

  it("reads structured ContextItem directly when provided", () => {
    const item = {
      id: "annotation:a1",
      verb: "channel.annotations.read",
      params: { annotation_id: "a1" },
      label: "test.md:L3-L16",
      kind: "annotation" as const,
    };
    const transfer = mockTransfer({
      [CHEERS_CONTEXT_MIME]: JSON.stringify({ uri: "cheers:annotation/a1", label: item.label, item }),
    });
    expect(readCheersDragItem(transfer)).toEqual(item);
  });

  it("falls back to canonical cheers: URI in text/plain", () => {
    const transfer = mockTransfer({
      "text/plain": "cheers:artifact/00000000-0000-4000-8000-000000000001",
    });
    expect(readCheersDragItem(transfer)).toMatchObject({
      kind: "file",
      verb: "channel.artifacts.read",
    });
  });

  it("ignores non-cheers plain text", () => {
    expect(readCheersDragItem(mockTransfer({ "text/plain": "https://example.com" }))).toBeNull();
  });
});
