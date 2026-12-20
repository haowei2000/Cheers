import type { MessageMention } from "@/types";

interface MarkdownNode {
  type: string;
  value?: string;
  children?: MarkdownNode[];
  data?: {
    hName: string;
    hProperties?: Record<string, string>;
  };
}

interface MentionMatchRule {
  label: string;
  uri: string;
  memberId: string;
  memberName: string;
  memberType: string;
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function buildRules(mentions: readonly MessageMention[]): MentionMatchRule[] {
  const seen = new Set<string>();
  const rules: MentionMatchRule[] = [];
  for (const mention of mentions) {
    const uri =
      mention.member_type === "bot"
        ? `cheers:bot/${mention.member_id}`
        : `cheers:user/${mention.member_id}`;
    const memberName = mention.display_name?.trim() || mention.username?.trim() || mention.member_id;
    for (const candidate of [mention.display_name, mention.username]) {
      const label = candidate?.trim();
      if (!label) continue;
      const key = label.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      rules.push({ label, uri, memberId: mention.member_id, memberName, memberType: mention.member_type });
    }
  }
  return rules.sort((a, b) => b.label.length - a.label.length);
}

/**
 * Highlight verified `message.mentions` tokens inside Markdown prose without
 * altering code blocks, inline code, or links.
 */
export function createRemarkMentions(mentions?: readonly MessageMention[]) {
  const rules = mentions && mentions.length > 0 ? buildRules(mentions) : [];
  if (rules.length === 0) return null;

  const alternation = rules.map((r) => escapeRegExp(r.label)).join("|");
  const pattern = new RegExp(`(^|\\s)@(${alternation})(?=$|\\s|[.,!?;:])`, "gi");
  const ruleByKey = new Map(rules.map((r) => [r.label.toLowerCase(), r]));

  return function remarkMentions() {
    return (tree: MarkdownNode) => {
      const walk = (node: MarkdownNode) => {
        if (
          !node.children ||
          node.type === "link" ||
          node.type === "linkReference" ||
          node.type === "code" ||
          node.type === "inlineCode"
        ) {
          return;
        }
        const next: MarkdownNode[] = [];
        for (const child of node.children) {
          if (child.type !== "text" || !child.value?.includes("@")) {
            walk(child);
            next.push(child);
            continue;
          }
          const source = child.value;
          let cursor = 0;
          pattern.lastIndex = 0;
          let match: RegExpExecArray | null;
          while ((match = pattern.exec(source)) !== null) {
            const prefix = match[1];
            const labelText = match[2];
            const start = match.index + prefix.length;
            const end = start + 1 + labelText.length;
            const rule = ruleByKey.get(labelText.toLowerCase());
            if (!rule) continue;
            if (start > cursor) {
              next.push({ type: "text", value: source.slice(cursor, start) });
            }
            next.push({
              type: "mentionChip",
              data: {
                hName: "span",
                hProperties: {
                  "data-mention-uri": rule.uri,
                  "data-mention-type": rule.memberType,
                  "data-mention-id": rule.memberId,
                  "data-mention-name": rule.memberName,
                  className: "rounded-sm bg-accent-400/15 px-1 text-accent-300 font-medium",
                },
              },
              children: [{ type: "text", value: source.slice(start, end) }],
            });
            cursor = end;
          }
          if (cursor < source.length) {
            next.push({ type: "text", value: source.slice(cursor) });
          }
        }
        node.children = next;
      };
      walk(tree);
    };
  };
}
