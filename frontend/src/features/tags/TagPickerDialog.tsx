import { useEffect, useState } from "react";
import toast from "react-hot-toast";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { Plus, Tag as TagIcon } from "@/components/icons/actions/action-icons";
import { tagTone } from "./TagList";
import { setCachedEntityTags } from "./useEntityTags";
import {
  attachTag,
  createTag,
  detachTag,
  listTags,
  listTagsByTarget,
  type Tag,
} from "@/api/tags";

export interface TagPickerDialogProps {
  /** Canonical CheersUri of the target entity (e.g. `cheers:message/<id>`). */
  targetUri: string;
  title?: string;
  workspaceId?: string;
  onClose: () => void;
  onChanged?: (attached: Tag[]) => void;
}

/**
 * Shared dialog for attaching, detaching, and creating tags on any CheersUri
 * entity from any `useContextSurface` right-click menu.
 */
export function TagPickerDialog({
  targetUri,
  title = "Manage tags",
  workspaceId,
  onClose,
  onChanged,
}: TagPickerDialogProps) {
  const [allTags, setAllTags] = useState<Tag[]>([]);
  const [attachedIds, setAttachedIds] = useState<Set<string>>(new Set());
  const [newName, setNewName] = useState("");
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);

  useEffect(() => {
    let active = true;
    setLoading(true);
    Promise.all([listTags(workspaceId), listTagsByTarget(targetUri)])
      .then(([tags, current]) => {
        if (!active) return;
        setAllTags(tags);
        setAttachedIds(new Set(current.map((t) => t.tag_id)));
      })
      .catch((err) => {
        if (active) toast.error(err instanceof Error ? err.message : "Failed to load tags");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [targetUri, workspaceId]);

  async function toggleTag(tag: Tag) {
    setBusyId(tag.tag_id);
    const shouldDetach = attachedIds.has(tag.tag_id);
    try {
      if (shouldDetach) {
        await detachTag(tag.tag_id, targetUri);
      } else {
        await attachTag(tag.tag_id, targetUri);
      }
      setAttachedIds((prev) => {
        const next = new Set(prev);
        if (shouldDetach) next.delete(tag.tag_id);
        else next.add(tag.tag_id);
        const attached = allTags.filter((t) => next.has(t.tag_id));
        setCachedEntityTags(targetUri, attached);
        onChanged?.(attached);
        return next;
      });
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to update tag");
    } finally {
      setBusyId(null);
    }
  }

  async function handleCreate() {
    const name = newName.trim();
    if (!name) return;
    setCreating(true);
    try {
      const created = await createTag({ name, workspace_id: workspaceId ?? null });
      await attachTag(created.tag_id, targetUri);
      const nextTags = [...allTags, { ...created, link_count: 1 }].sort((a, b) =>
        a.name.localeCompare(b.name),
      );
      const nextIds = new Set(attachedIds);
      nextIds.add(created.tag_id);
      setAllTags(nextTags);
      setAttachedIds(nextIds);
      setNewName("");
      const attached = nextTags.filter((t) => nextIds.has(t.tag_id));
      setCachedEntityTags(targetUri, attached);
      onChanged?.(attached);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to create tag");
    } finally {
      setCreating(false);
    }
  }

  return (
    <Dialog title={title} onClose={onClose}>
      <div className="space-y-4">
        <div className="flex items-center gap-2">
          <Input
            value={newName}
            onChange={(event) => setNewName(event.target.value)}
            placeholder="New tag name"
            aria-label="New tag name"
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void handleCreate();
              }
            }}
          />
          <Button
            action="add"
            content="iconText"
            variant="secondary"
            label={creating ? "Adding..." : "Add tag"}
            disabled={creating || !newName.trim()}
            onClick={() => void handleCreate()}
          >
            <Plus aria-hidden="true" />
          </Button>
        </div>
        {loading ? (
          <EmptyState icon={TagIcon} title="Loading tags..." />
        ) : allTags.length === 0 ? (
          <EmptyState
            icon={TagIcon}
            title="No tags yet"
            hint="Create a tag above to organize this item."
          />
        ) : (
          <ItemList presentationLevel="medium" controlSize="regular">
            {allTags.map((tag) => {
              const attached = attachedIds.has(tag.tag_id);
              const busy = busyId === tag.tag_id;
              return (
                <OperationsItem
                  key={tag.tag_id}
                  leading={
                    <Badge tone={tagTone(tag.color)} indicator>
                      {tag.name}
                    </Badge>
                  }
                  title={tag.description || tag.uri}
                  actions={
                    <Button
                      action={attached ? "remove" : "add"}
                      variant={attached ? "ghost" : "secondary"}
                      controlSize="compact"
                      disabled={busy}
                      label={attached ? "Remove" : "Attach"}
                      onClick={() => void toggleTag(tag)}
                    />
                  }
                />
              );
            })}
          </ItemList>
        )}
      </div>
    </Dialog>
  );
}
