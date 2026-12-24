import { expect, it, vi } from "vitest";
import { createHookHarness } from "@/test/hookHarness";
import { clearClientSessionData } from "@/lib/clientSession";
import { listTagsByTargets, type Tag } from "@/api/tags";
import { useEntityTags } from "./useEntityTags";

vi.mock("react", async (original) => ({ ...await original<typeof import("react")>(), ...await import("@/test/hookHarness") }));
vi.mock("@/api/tags", () => ({ listTagsByTargets: vi.fn() }));

it("drops personal tags and ignores an old account's delayed response", async () => {
  const uri = "cheers:channel/shared";
  const oldTag = { tag_id: "old", name: "Private to account A" } as Tag;
  const newTag = { tag_id: "new", name: "Private to account B" } as Tag;
  let finishOld!: (tags: Record<string, Tag[]>) => void;
  vi.mocked(listTagsByTargets)
    .mockImplementationOnce(() => new Promise((resolve) => { finishOld = resolve; }))
    .mockResolvedValueOnce({ [uri]: [newTag] });
  const harness = createHookHarness();
  const render = () => harness.render(() => useEntityTags([uri]));
  render();
  clearClientSessionData();
  expect(render()).toEqual({});
  await vi.waitFor(() => expect(render()[uri]).toEqual([newTag]));
  finishOld({ [uri]: [oldTag] });
  await Promise.resolve();
  expect(render()[uri]).toEqual([newTag]);
  harness.unmount();
});
