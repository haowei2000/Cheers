import { Badge, type BadgeTone } from "@/components/ui/badge";
import { ControlTrigger } from "@/components/ui/control-trigger";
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
  /** Optional click handler (e.g. jump to `/tags?tag=<id>` or filter locally). */
  onTagClick?: (tag: Tag) => void;
  className?: string;
}

/**
 * Compact tag strip built on the `Badge` primitive.
 * Renders nothing when `tags` is empty so untagged items stay visually quiet.
 */
export function TagList({ tags, maxVisible = 3, onTagClick, className }: TagListProps) {
  if (tags.length === 0) return null;
  const visible = tags.slice(0, maxVisible);
  const overflow = tags.length - visible.length;
  return (
    <div className={className ?? "flex flex-wrap items-center gap-1"}>
      {visible.map((tag) =>
        onTagClick ? (
          <ControlTrigger
            key={tag.tag_id}
            controlSize="compact"
            controlWidth="content"
            aria-label={`Filter by tag ${tag.name}`}
            onClick={(event) => {
              event.stopPropagation();
              onTagClick(tag);
            }}
            className="h-auto bg-transparent hover:bg-transparent"
          >
            <Badge tone={tagTone(tag.color)} indicator>
              {tag.name}
            </Badge>
          </ControlTrigger>
        ) : (
          <Badge key={tag.tag_id} tone={tagTone(tag.color)} indicator>
            {tag.name}
          </Badge>
        ),
      )}
      {overflow > 0 && (
        <Badge tone="neutral" title={tags.slice(maxVisible).map((t) => t.name).join(", ")}>
          +{overflow}
        </Badge>
      )}
    </div>
  );
}
