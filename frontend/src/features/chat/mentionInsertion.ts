/** @file Helpers for inserting mention tokens into composer drafts. */

import type { MentionCandidate } from "./MessageComposer";

/** Escape user-visible mention labels before placing them in a regular expression. */
function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function mentionPattern(label: string): RegExp {
  return new RegExp(`(^|\\s)@${escapeRegExp(label.trim())}(?=$|\\s|[.,!?;:])`, "g");
}

export function hasMentionToken(text: string, label: string): boolean {
  return Boolean(label.trim()) && mentionPattern(label).test(text);
}

/** Prefer the longest picked label so @Ada Bot never also addresses @Ada. */
export function pickedMentionsInText(text: string, picked: readonly MentionCandidate[]): MentionCandidate[] {
  let remaining = text;
  const found = new Set<string>();
  const matchedLabels = new Set<string>();
  for (const candidate of [...picked].sort((a, b) => b.label.length - a.label.length)) {
    const label = candidate.label.trim();
    if (!matchedLabels.has(label) && !hasMentionToken(remaining, label)) continue;
    found.add(candidate.id);
    matchedLabels.add(label);
    remaining = remaining.replace(mentionPattern(label), "$1");
  }
  return picked.filter((candidate, index) => found.has(candidate.id) && picked.findIndex(item => item.id === candidate.id) === index);
}

/** Recipient tokens alone are an address, not a message body. */
export function hasComposerBody(text: string, labels: string[]): boolean {
  const withoutMentions = [...labels].sort((a, b) => b.length - a.length)
    .reduce((body, label) => body.replace(mentionPattern(label), "$1"), text);
  return withoutMentions.trim().length > 0;
}

/** Continue with individual recipients that still exist in the current channel roster. */
export function createMentionContinuation(
  sent: readonly MentionCandidate[],
  mentionables: readonly MentionCandidate[],
  fixedSession = false,
): { text: string; picked: MentionCandidate[] } {
  const picked = fixedSession ? [] : sent
    .filter(p => p.type !== "group")
    .flatMap(p => mentionables.find(candidate => candidate.id === p.id && candidate.type !== "group") ?? [])
    .filter((p, index, all) => all.findIndex(candidate => candidate.id === p.id) === index);
  return { text: picked.reduce((body, p) => appendMentionToken(body, p.label), ""), picked };
}

export interface MentionHighlightRange {
  start: number;
  end: number;
  label: string;
}

/**
 * Find non-overlapping `@label` spans in a draft for mirrored backdrop highlighting.
 * Matches longest labels first so `@Ada` never partially highlights `@Ada Bot`.
 */
export function findMentionHighlightRanges(
  text: string,
  picked: readonly MentionCandidate[],
): MentionHighlightRange[] {
  if (!text || picked.length === 0) return [];
  const labels = Array.from(
    new Set(picked.map((candidate) => candidate.label.trim()).filter(Boolean)),
  ).sort((a, b) => b.length - a.length);
  const ranges: MentionHighlightRange[] = [];

  for (const label of labels) {
    const regex = mentionPattern(label);
    let match: RegExpExecArray | null;
    while ((match = regex.exec(text)) !== null) {
      const prefixLen = match[1].length;
      const start = match.index + prefixLen;
      const end = start + 1 + label.length;
      if (ranges.some((r) => start < r.end && end > r.start)) continue;
      ranges.push({ start, end, label });
    }
  }

  return ranges.sort((a, b) => a.start - b.start);
}

export interface MentionEntry {
  target: string;
  mode: "notify" | "delegate";
  offset?: number;
  length?: number;
}

export interface NormalizedMentions {
  entries: MentionEntry[];
  /** Survivors including unique exact-match manually typed mentions, for routing & continuation. */
  candidates: MentionCandidate[];
}

function mentionTargetUri(candidate: MentionCandidate, channelId?: string): string {
  if (candidate.type === "bot") return `cheers:bot/${candidate.id}`;
  if (candidate.type === "user") return `cheers:user/${candidate.id}`;
  return channelId ? `cheers:channel/${channelId}#members` : `cheers:group/${candidate.id}`;
}

/** Mask code fences, inline code, and emails with spaces so character offsets stay intact. */
function maskNonMentionRegions(text: string): string {
  const mask = (segment: string) => " ".repeat(segment.length);
  return text
    .replace(/```[\s\S]*?```/g, mask)
    .replace(/`[^`\n]*`/g, mask)
    .replace(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g, mask);
}

/**
 * Normalize both dropdown-picked and manually typed `@token` mentions into a
 * single `MentionEntry[]` representation.
 *
 * - Picked mentions still present in `text` always take priority.
 * - Bare `@token` mentions outside code blocks/inline code/emails are resolved
 *   only when they uniquely and exactly match one candidate's label/username
 *   (case-insensitive). Ambiguous or unknown tokens remain plain text.
 */
export function normalizeMentions(
  text: string,
  picked: readonly MentionCandidate[],
  mentionables: readonly MentionCandidate[],
  channelId?: string,
): NormalizedMentions {
  const pickedRanges = findMentionHighlightRanges(text, picked);
  const pickedSurvivors = pickedMentionsInText(text, picked);
  const entries: MentionEntry[] = [];
  const candidates: MentionCandidate[] = [];
  const seenTargets = new Set<string>();
  const covered: Array<{ start: number; end: number }> = pickedRanges.map((r) => ({
    start: r.start,
    end: r.end,
  }));

  for (const candidate of pickedSurvivors) {
    const target = mentionTargetUri(candidate, channelId);
    if (seenTargets.has(target)) continue;
    seenTargets.add(target);
    const range = pickedRanges.find((r) => r.label === candidate.label.trim());
    entries.push({
      target,
      mode: "notify",
      ...(range ? { offset: range.start, length: range.end - range.start } : {}),
    });
    candidates.push(candidate);
  }

  const scanText = maskNonMentionRegions(text);
  // Match known mentionable labels/usernames longest-first so multi-word display
  // names like "@System Administrator" resolve properly when typed manually.
  const candidateLabels = Array.from(
    new Set(
      mentionables
        .flatMap((c) => [c.label, c.sublabel])
        .map((s) => s?.trim() ?? "")
        .filter(Boolean),
    ),
  ).sort((a, b) => b.length - a.length);

  for (const label of candidateLabels) {
    const needle = label.toLowerCase();
    const matches = mentionables.filter(
      (candidate) =>
        candidate.label.trim().toLowerCase() === needle ||
        candidate.sublabel?.trim().toLowerCase() === needle,
    );
    const regex = new RegExp(`(^|\\s)@${escapeRegExp(label)}(?=$|\\s|[.,!?;:])`, "gi");
    let match: RegExpExecArray | null;
    while ((match = regex.exec(scanText)) !== null) {
      const start = match.index + match[1].length;
      const end = start + 1 + label.length;
      if (covered.some((r) => start < r.end && end > r.start)) continue;

      // Reserve the longest matching span even when ambiguous so "@Ada Bot"
      // never falls through to a shorter "@Ada" recipient.
      covered.push({ start, end });
      if (matches.length !== 1) continue;

      const resolved = matches[0];
      const target = mentionTargetUri(resolved, channelId);
      if (seenTargets.has(target)) continue;
      seenTargets.add(target);
      entries.push({
        target,
        mode: "notify",
        offset: start,
        length: end - start,
      });
      candidates.push(resolved);
    }
  }

  return { entries, candidates };
}

/**
 * Add a picked mention at the end of a draft without disturbing typed text.
 * Existing standalone tokens are kept once, while prefix matches such as
 * `@Ann` inside `@Anna` do not suppress the requested mention.
 */
export function appendMentionToken(text: string, label: string): string {
  const token = `@${label.trim()}`;
  if (token === "@") return text;

  if (hasMentionToken(text, label)) return text;

  const separator = text.length > 0 && !/\s$/.test(text) ? " " : "";
  return `${text}${separator}${token} `;
}
