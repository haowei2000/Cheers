import { describe, expect, it } from "vitest";
import { appendMentionToken, createMentionContinuation, findMentionHighlightRanges, hasComposerBody, hasMentionToken, normalizeMentions, pickedMentionsInText } from "./mentionInsertion";

describe("appendMentionToken", () => {
  it("adds a mention to an empty draft", () => {
    expect(appendMentionToken("", "Alice")).toBe("@Alice ");
  });

  it("preserves typed text and inserts one separating space", () => {
    expect(appendMentionToken("Can you review this?", "AI Team Bot")).toBe(
      "Can you review this? @AI Team Bot ",
    );
  });

  it("does not duplicate an existing standalone mention", () => {
    expect(appendMentionToken("Hi @Alice, please check", "Alice")).toBe(
      "Hi @Alice, please check",
    );
  });

  it("does not mistake a longer mention for the requested token", () => {
    expect(appendMentionToken("Hi @AliceBot", "Alice")).toBe(
      "Hi @AliceBot @Alice ",
    );
  });
});

describe("mention continuation", () => {
  const bot = { id: "bot-1", label: "Ada", type: "bot" as const };
  const person = { id: "user-1", label: "Ann", type: "user" as const };
  const group = { id: "all", label: "all", type: "group" as const };

  it("retains individual recipients once using their current identity labels", () => {
    expect(createMentionContinuation([bot, person, bot], [{ ...bot, label: "Ada Bot" }, person])).toEqual({
      text: "@Ada Bot @Ann ", picked: [{ ...bot, label: "Ada Bot" }, person],
    });
  });

  it("does not carry broadcasts, departed members, or fixed session targets forward", () => {
    expect(createMentionContinuation([bot, person, group], [person, group]).text).toBe("@Ann ");
    expect(createMentionContinuation([bot], [bot], true)).toEqual({ text: "", picked: [] });
  });

  it("treats recipients alone as empty while preserving real message text", () => {
    expect(hasComposerBody("@Ada @Ann ", ["Ada", "Ann"])).toBe(false);
    expect(hasComposerBody("@Ada Bot ", ["Ada", "Ada Bot"])).toBe(false);
    expect(hasComposerBody("@Ada review this", ["Ada"])).toBe(true);
    expect(hasComposerBody("@Anna hello", ["Ann"])).toBe(true);
  });

  it("matches full tokens instead of routing label prefixes", () => {
    expect(hasMentionToken("@Anna hello", "Ann")).toBe(false);
    expect(hasMentionToken("@Ann, hello", "Ann")).toBe(true);
    expect(hasMentionToken("@Ada Bot hello", "Ada Bot")).toBe(true);
    const longer = { id: "bot-2", label: "Ada Bot", type: "bot" as const };
    expect(pickedMentionsInText("@Ada Bot hello", [bot, longer])).toEqual([longer]);
    expect(pickedMentionsInText("@Ada @Ada Bot hello", [bot, longer])).toEqual([bot, longer]);
    const sameName = { ...bot, id: "bot-3" };
    expect(pickedMentionsInText("@Ada hello", [bot, sameName, bot])).toEqual([bot, sameName]);
  });

  it("finds non-overlapping mention highlight ranges preferring longer labels", () => {
    const longer = { id: "bot-2", label: "Ada Bot", type: "bot" as const };
    expect(findMentionHighlightRanges("hi @Ada and @Ada Bot!", [bot, longer])).toEqual([
      { start: 3, end: 7, label: "Ada" },
      { start: 12, end: 20, label: "Ada Bot" },
    ]);
    expect(findMentionHighlightRanges("@Ada Bot hello", [bot, longer])).toEqual([
      { start: 0, end: 8, label: "Ada Bot" },
    ]);
    expect(findMentionHighlightRanges("email a@Ada.com", [bot])).toEqual([]);
  });

  it("normalizes picked and uniquely matched manually typed mentions while skipping code and emails", () => {
    const ch = "00000000-0000-0000-0000-000000000002";
    const ada = { id: "bot-1", label: "Ada", sublabel: "ada", type: "bot" as const };
    const bob = { id: "user-1", label: "Bob", sublabel: "bob", type: "user" as const };
    const all = { id: "all", label: "all", sublabel: "Everyone in the channel", type: "group" as const };
    const dupA = { id: "user-2", label: "Alex", sublabel: "alex1", type: "user" as const };
    const dupB = { id: "user-3", label: "Alex", sublabel: "alex2", type: "user" as const };
    const roster = [ada, bob, all, dupA, dupB];

    const result = normalizeMentions(
      "Hi @Ada please check @bob, @alex, @all, `@bob`, ```\n@bob\n```, and a@bob.com",
      [ada],
      roster,
      ch,
    );
    expect(result.entries).toEqual([
      { target: "cheers:bot/bot-1", mode: "notify", offset: 3, length: 4 },
      { target: "cheers:user/user-1", mode: "notify", offset: 21, length: 4 },
      { target: `cheers:channel/${ch}#members`, mode: "notify", offset: 34, length: 4 },
    ]);
    expect(result.candidates.map((c) => c.id)).toEqual(["bot-1", "user-1", "all"]);
  });

  it("matches manually typed multi-word display names", () => {
    const admin = { id: "u-admin", label: "System Administrator", sublabel: "admin", type: "user" as const };
    const result = normalizeMentions("hi @System Administrator!", [], [admin], "ch-1");
    expect(result.entries).toEqual([
      { target: "cheers:user/u-admin", mode: "notify", offset: 3, length: 21 },
    ]);
    expect(result.candidates.map((c) => c.id)).toEqual(["u-admin"]);
  });
});
