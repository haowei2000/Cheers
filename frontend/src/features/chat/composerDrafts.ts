import { uuidV7, isSubmissionID } from "@/lib/submissions/types";
import type { FileInfo } from "@/types";
import type { MentionCandidate } from "./MessageComposer";
import type { ContextItem } from "./context/contextPick";

export interface SuggestionBinding { key: string; insertedText: string; context?: ContextItem; mention?: MentionCandidate }

export interface ComposerDraft {
  textOwner: string;
  text: string;
  attachments: FileInfo[];
  picked: MentionCandidate[];
  transcribedIds: Set<string>;
  suggestionBindings?: SuggestionBinding[];
}

const draftsByChannel = new Map<string, ComposerDraft>();
const draftKey = (channelId: string) => `cheers.draft.${channelId}`;

export function clearComposerDrafts(): void {
  draftsByChannel.clear();
}

export function getComposerDraft(channelId?: string): ComposerDraft | undefined {
  return channelId ? draftsByChannel.get(channelId) : undefined;
}

export function stashComposerDraft(channelId: string, draft: ComposerDraft): void {
  if (draft.text || draft.attachments.length) draftsByChannel.set(channelId, draft);
  else draftsByChannel.delete(channelId);
}

export function restoreComposerText(channelId?: string): string {
  if (!channelId) return "";
  const memoryDraft = draftsByChannel.get(channelId);
  if (memoryDraft) return memoryDraft.text;
  try {
    return sessionStorage.getItem(draftKey(channelId)) ?? "";
  } catch {
    return "";
  }
}

const ownerKey = (channelId: string) => `cheers.draft.owner.${channelId}`;

export function restoreTextOwner(channelId?: string): string {
  if (channelId) {
    const draft = draftsByChannel.get(channelId);
    if (draft) return draft.textOwner;
    try {
      const owner = sessionStorage.getItem(ownerKey(channelId));
      if (owner && isSubmissionID(owner)) return owner;
    } catch { /* No durable proof of ownership. */ }
  }
  return uuidV7();
}

export function persistComposerText(channelId: string, text: string, owner: string): void {
  try {
    // Invalidate first so a partial storage write cannot attach stale ownership.
    sessionStorage.removeItem(ownerKey(channelId));
    if (text) {
      sessionStorage.setItem(draftKey(channelId), text);
      sessionStorage.setItem(ownerKey(channelId), owner);
    }
    else sessionStorage.removeItem(draftKey(channelId));
  } catch {
    // The in-memory draft still covers channel switches in restricted contexts.
  }
}

const bindingKey = (channelId: string) => `cheers.draft.suggestionBindings.${channelId}`;
const mentionsKey = (channelId: string) => `cheers.draft.mentions.${channelId}`;

/** Preserve stable routing identities alongside the existing per-channel draft text. */
export function restoreComposerMentions(channelId?: string): MentionCandidate[] {
  if (!channelId) return [];
  const memory = draftsByChannel.get(channelId)?.picked;
  if (memory) return memory;
  try {
    const raw: unknown = JSON.parse(sessionStorage.getItem(mentionsKey(channelId)) ?? "[]");
    return Array.isArray(raw) ? raw.filter((item): item is MentionCandidate =>
      item && typeof item.id === "string" && typeof item.label === "string" &&
      ["user", "bot", "group"].includes(item.type),
    ) : [];
  } catch { return []; }
}

export function persistComposerMentions(channelId: string, picked: MentionCandidate[]): void {
  try {
    if (picked.length) sessionStorage.setItem(mentionsKey(channelId), JSON.stringify(picked));
    else sessionStorage.removeItem(mentionsKey(channelId));
  } catch { /* The in-memory draft still preserves mention identities. */ }
}

export function restoreSuggestionBindings(channelId?: string): SuggestionBinding[] {
  if (!channelId) return [];
  const memory = draftsByChannel.get(channelId)?.suggestionBindings;
  if (memory) return memory;
  try {
    const raw = JSON.parse(sessionStorage.getItem(bindingKey(channelId)) ?? "[]");
    return Array.isArray(raw) ? raw.filter((b) => b && typeof b.key === "string" && typeof b.insertedText === "string") : [];
  } catch { return []; }
}

export function persistSuggestionBindings(channelId: string, bindings: SuggestionBinding[]): void {
  try {
    if (bindings.length) sessionStorage.setItem(bindingKey(channelId), JSON.stringify(bindings));
    else sessionStorage.removeItem(bindingKey(channelId));
  } catch { /* Draft still survives channel switches in memory. */ }
}
