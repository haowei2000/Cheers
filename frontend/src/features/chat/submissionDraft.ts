import { fromJsonString } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "@cheers/contracts/chat/v2";
import { exactInputJSON } from "@/api/messageSubmissionContract";
import type { PendingSubmission } from "@/lib/submissions/types";
import type { ComposerDraft } from "./composerDrafts";
import { toBundle, useContextPickStore, type ContextItem } from "./context/contextPick";

export function reconcileSentDraft(current: ComposerDraft, sentOwner: string | undefined, fileIDs: readonly string[]): ComposerDraft {
  const clearText = sentOwner !== undefined && current.textOwner === sentOwner;
  return {
    ...current,
    text: clearText ? "" : current.text,
    picked: clearText ? [] : current.picked,
    suggestionBindings: clearText ? [] : current.suggestionBindings,
    attachments: current.attachments.filter((file) => !fileIDs.includes(file.file_id)),
    transcribedIds: new Set([...current.transcribedIds].filter((id) => !fileIDs.includes(id))),
  };
}
export function reconcileSubmissionDraft(current: ComposerDraft, pending: PendingSubmission): ComposerDraft {
  const request = fromJsonString(SendMessageRequestSchema, pending.request);
  if (request.body.case !== "text" || request.interaction) return current;
  return reconcileSentDraft(current, pending.textOwner, request.fileIds);
}
export function acknowledgeSubmissionContext(pending: PendingSubmission, originalPicks: readonly ContextItem[]): void {
  const request = fromJsonString(SendMessageRequestSchema, pending.request);
  if (request.body.case !== "text" || request.interaction) return;
  const { channel } = pending.scope;
  const store = useContextPickStore.getState();
  for (const item of store.byChannel[channel] ?? []) {
    if (!originalPicks.includes(item)) continue;
    const wire = toBundle([item], channel)?.items[0];
    if (!wire) continue;
    try {
      const params = exactInputJSON(wire.params);
      if (request.contextRefs.some((reference) => reference.target.case === "read" && reference.target.value.verb === wire.verb
          && reference.target.value.paramsJson === params && reference.label === wire.label)) store.remove(channel, item.id);
    } catch { /* An edited/unrepresentable reference is kept in the current draft. */ }
  }
}
