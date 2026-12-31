import { describe, expect, it } from "vitest";
import { encodeTextSubmission } from "@/api/messageSubmissionContract";
import { reconcileSentDraft, acknowledgeSubmissionContext } from "./submissionDraft";
import { useContextPickStore, toBundle } from "./context/contextPick";
import type { ComposerDraft } from "./composerDrafts";
import type { FileInfo } from "@/types";
const id = "019b659f-bc00-7000-8000-000000000001";

describe("confirmed composer reconciliation", () => {
  const draft = (): ComposerDraft => ({ textOwner: id, text: "Original", attachments: [{ file_id: "old" }, { file_id: "new" }] as FileInfo[], picked: [], transcribedIds: new Set(["old", "new"]) });
  it("clears only confirmed text and files while preserving later edits", () => {
    expect(reconcileSentDraft(draft(), id, ["old"])).toMatchObject({ text: "", attachments: [{ file_id: "new" }], transcribedIds: new Set(["new"]) });
    const edited = { ...draft(), textOwner: "later", text: "Later instruction" };
    expect(reconcileSentDraft(edited, id, ["old"]).text).toBe("Later instruction");
  });
  it("keeps a repeated draft with new mentions and suggestion bindings", () => {
    const repeated = { ...draft(), textOwner: "later", picked: [{ type: "bot" as const, id: "two", label: "Helper" }],
      suggestionBindings: [{ key: "later", insertedText: "Original" }] };
    expect(reconcileSentDraft(repeated, id, [])).toEqual(repeated);
    expect(reconcileSentDraft(repeated, undefined, [])).toEqual(repeated);
  });
  it("retains Context added or changed while waiting for confirmation", () => {
    const original = { id: "plan", verb: "channel.plan.read", params: { version: 1 }, label: "Plan", kind: "plan" as const };
    const later = { ...original, id: "later", label: "Later", params: { version: 2 } };
    const request = encodeTextSubmission(id, "Original", { context_bundle: toBundle([original], "channel") });
    useContextPickStore.setState({ byChannel: { channel: [original, later] } });
    acknowledgeSubmissionContext({ version: 1, scope: { server: "https://example.test/api/v1/", account: "viewer", channel: "channel" }, id, request, draft: "Original" }, [original]);
    expect(useContextPickStore.getState().byChannel.channel).toEqual([later]);
    useContextPickStore.setState({ byChannel: { channel: [{ ...original, params: { version: 2 } }] } });
    acknowledgeSubmissionContext({ version: 1, scope: { server: "https://example.test/api/v1/", account: "viewer", channel: "channel" }, id, request, draft: "Original" }, [original]);
    expect(useContextPickStore.getState().byChannel.channel).toHaveLength(1);
    const reattached = { ...original };
    useContextPickStore.setState({ byChannel: { channel: [reattached] } });
    acknowledgeSubmissionContext({ version: 1, scope: { server: "https://example.test/api/v1/", account: "viewer", channel: "channel" }, id, request, draft: "Original" }, [original]);
    expect(useContextPickStore.getState().byChannel.channel).toEqual([reattached]);
    useContextPickStore.setState({ byChannel: {} });
  });
});
