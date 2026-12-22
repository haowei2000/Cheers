import { Badge, type BadgeTone } from "@/components/ui/badge";
import type { Tag } from "@/api/tags";

export function tagTone(color: string): BadgeTone {
  switch (color) {
    case "accent":
    case "success":
    case "warning":
    case "danger":
    case "info":
    case "mention":
      return color;
    default:
      return "neutral";
  }
}

export interface TagListProps {
  tags: Tag[];
  /** Maximum number of visible tags before collapsing the rest into `+N`. */
  maxVisible?: number;
  className?: string;
}

/**
 * Compact read-only tag strip built on the `Badge` primitive.
 * Renders nothing when `tags` is empty so untagged items stay visually quiet.
 */
export function TagList({ tags, maxVisible = 3, className }: TagListProps) {
  if (tags.length === 0) return null;
  const visible = tags.slice(0, maxVisible);
  const overflow = tags.length - visible.length;
  return (
    <div className={className ?? "flex flex-wrap items-center gap-1"}>
      {visible.map((tag) => (
        <Badge key={tag.tag_id} tone={tagTone(tag.color)} indicator>
          {tag.name}
        </Badge>
      ))}
      {overflow > 0 && (
        <Badge tone="neutral" title={tags.slice(maxVisible).map((t) => t.name).join(", ")}>
          +{overflow}
        </Badge>
      )}
    </div>
  );
}
