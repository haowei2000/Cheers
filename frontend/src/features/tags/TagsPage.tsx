import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import toast from "react-hot-toast";
import { PageLayout } from "@/components/ui/page-layout";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { SectionHead } from "@/components/ui/field";
import { Plus, Tag as TagIcon } from "@/components/icons/actions/action-icons";
import { getChannel } from "@/api/channels";
import { tagTone } from "./TagList";
import {
  createTag,
  deleteTag,
  detachTag,
  listTagLinks,
  listTags,
  type Tag,
  type TagLink,
} from "@/api/tags";

function parseTargetUri(uri: string): { kind: string; id: string } | null {
  const withoutScheme = uri.startsWith("cheers:") ? uri.slice("cheers:".length) : "";
  const [kind, rawId] = withoutScheme.split("/");
  const id = rawId?.split("?")[0]?.split("#")[0];
  if (!kind || !id) return null;
  return { kind, id };
}

function canOpenTargetUri(uri: string): boolean {
  const parsed = parseTargetUri(uri);
  if (!parsed) return false;
  return ["channel", "bot", "host", "workspace"].includes(parsed.kind);
}

export default function TagsPage() {
  const navigate = useNavigate();
  const [tags, setTags] = useState<Tag[]>([]);
  const [selectedTagId, setSelectedTagId] = useState<string | null>(null);
  const [links, setLinks] = useState<TagLink[]>([]);
  const [newName, setNewName] = useState("");
  const [loading, setLoading] = useState(true);
  const [loadingLinks, setLoadingLinks] = useState(false);
  const [creating, setCreating] = useState(false);

  const selectedTag = tags.find((t) => t.tag_id === selectedTagId) ?? null;

  async function refreshTags() {
    setLoading(true);
    try {
      const rows = await listTags();
      setTags(rows);
      setSelectedTagId((prev) =>
        prev && rows.some((r) => r.tag_id === prev)
          ? prev
          : rows[0]?.tag_id ?? null,
      );
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to load tags");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refreshTags();
  }, []);

  useEffect(() => {
    if (!selectedTagId) {
      setLinks([]);
      return;
    }
    let active = true;
    setLoadingLinks(true);
    listTagLinks(selectedTagId)
      .then((rows) => {
        if (active) setLinks(rows);
      })
      .catch((err) => {
        if (active) toast.error(err instanceof Error ? err.message : "Failed to load tagged items");
      })
      .finally(() => {
        if (active) setLoadingLinks(false);
      });
    return () => {
      active = false;
    };
  }, [selectedTagId]);

  async function handleCreate() {
    const name = newName.trim();
    if (!name) return;
    setCreating(true);
    try {
      const created = await createTag({ name });
      setTags((prev) => [...prev, created].sort((a, b) => a.name.localeCompare(b.name)));
      setSelectedTagId(created.tag_id);
      setNewName("");
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to create tag");
    } finally {
      setCreating(false);
    }
  }

  async function handleDelete(tag: Tag) {
    try {
      await deleteTag(tag.tag_id);
      const remaining = tags.filter((t) => t.tag_id !== tag.tag_id);
      setTags(remaining);
      if (selectedTagId === tag.tag_id) {
        setSelectedTagId(remaining[0]?.tag_id ?? null);
      }
      toast.success(`Deleted tag "${tag.name}"`);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to delete tag");
    }
  }

  async function openTargetUri(uri: string) {
    const parsed = parseTargetUri(uri);
    if (!parsed) return;
    switch (parsed.kind) {
      case "channel":
        try {
          const ch = await getChannel(parsed.id);
          navigate(
            ch.workspace_id
              ? `/chat/${encodeURIComponent(ch.workspace_id)}/${encodeURIComponent(ch.channel_id)}`
              : "/chat",
          );
        } catch (err) {
          toast.error(err instanceof Error ? err.message : "Unable to open channel");
        }
        return;
      case "workspace":
        navigate(`/chat/${encodeURIComponent(parsed.id)}`);
        return;
      case "bot":
        navigate("/fleet/bots");
        return;
      case "host":
        navigate("/fleet/hosts");
        return;
      default:
        return;
    }
  }

  async function handleDetach(link: TagLink) {
    try {
      await detachTag(link.tag_id, link.target_uri);
      setLinks((prev) => prev.filter((item) => item.link_id !== link.link_id));
      setTags((prev) =>
        prev.map((t) =>
          t.tag_id === link.tag_id
            ? { ...t, link_count: Math.max(0, t.link_count - 1) }
            : t,
        ),
      );
    } catch (err) {
      toast.error(err instanceof Error ? err.message : "Failed to detach item");
    }
  }

  return (
    <PageLayout
      title="Tags"
      description="Group channels, messages, artifacts, bots, and hosts under shared labels."
      icon={TagIcon}
    >
      <div className="space-y-6">
        <div className="flex items-center gap-2 max-w-md">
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
            label={creating ? "Creating..." : "New tag"}
            disabled={creating || !newName.trim()}
            onClick={() => void handleCreate()}
          >
            <Plus aria-hidden="true" />
          </Button>
        </div>

        {loading ? (
          <EmptyState icon={TagIcon} title="Loading tags..." />
        ) : tags.length === 0 ? (
          <EmptyState
            icon={TagIcon}
            title="No tags yet"
            hint="Create a tag above, or right-click any channel or message to add one."
          />
        ) : (
          <div className="grid gap-6 md:grid-cols-2">
            <div className="space-y-3">
              <SectionHead>All tags ({tags.length})</SectionHead>
              <ItemList presentationLevel="medium" controlSize="regular">
                {tags.map((tag) => (
                  <OperationsItem
                    key={tag.tag_id}
                    selected={tag.tag_id === selectedTagId}
                    leading={
                      <Badge tone={tagTone(tag.color)} indicator>
                        {tag.name}
                      </Badge>
                    }
                    title={tag.description || `${tag.link_count} linked item${tag.link_count === 1 ? "" : "s"}`}
                    actions={
                      <>
                        <Button
                          action="open"
                          variant={tag.tag_id === selectedTagId ? "secondary" : "ghost"}
                          controlSize="compact"
                          label={tag.tag_id === selectedTagId ? "Selected" : "View"}
                          onClick={() => setSelectedTagId(tag.tag_id)}
                        />
                        <Button
                          action="delete"
                          variant="ghost"
                          controlSize="compact"
                          label="Delete"
                          onClick={() => void handleDelete(tag)}
                        />
                      </>
                    }
                  />
                ))}
              </ItemList>
            </div>

            <div className="space-y-3">
              <SectionHead>
                {selectedTag ? `Items in "${selectedTag.name}"` : "Tagged items"}
              </SectionHead>
              {loadingLinks ? (
                <EmptyState icon={TagIcon} title="Loading items..." />
              ) : links.length === 0 ? (
                <EmptyState
                  icon={TagIcon}
                  title="No items tagged yet"
                  hint="Right-click a channel or message and choose Manage tags."
                />
              ) : (
                <ItemList presentationLevel="medium" controlSize="regular">
                  {links.map((link) => {
                    const canOpen = canOpenTargetUri(link.target_uri);
                    return (
                      <OperationsItem
                        key={link.link_id}
                        title={link.target_uri}
                        subtitle={new Date(link.created_at).toLocaleString()}
                        actions={
                          <>
                            {canOpen && (
                              <Button
                                action="open"
                                variant="ghost"
                                controlSize="compact"
                                label="Open"
                                onClick={() => void openTargetUri(link.target_uri)}
                              />
                            )}
                            <Button
                              action="remove"
                              variant="ghost"
                              controlSize="compact"
                              label="Remove"
                              onClick={() => void handleDetach(link)}
                            />
                          </>
                        }
                      />
                    );
                  })}
                </ItemList>
              )}
            </div>
          </div>
        )}
      </div>
    </PageLayout>
  );
}
