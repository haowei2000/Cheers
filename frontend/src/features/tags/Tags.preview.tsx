import { useState } from "react";
import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";
import { PageLayout } from "@/components/ui/page-layout";
import { ThemeProvider } from "@/components/ui/theme";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { SectionHead } from "@/components/ui/field";
import { Plus, Tag as TagIcon } from "@/components/icons/actions/action-icons";
import type { Tag, TagLink } from "@/api/tags";
import { TagList, tagTone } from "./TagList";
import "@/index.css";

const NOW = "2026-12-20T09:45:00Z";

const INITIAL_TAGS: Tag[] = [
  {
    tag_id: "tag-launch",
    uri: "cheers:tag/tag-launch",
    owner_user_id: "u-1",
    workspace_id: "ws-1",
    name: "Q2-Launch",
    color: "accent",
    description: "Everything blocking the Q2 release",
    link_count: 4,
    created_at: NOW,
    updated_at: NOW,
  },
  {
    tag_id: "tag-urgent",
    uri: "cheers:tag/tag-urgent",
    owner_user_id: "u-1",
    workspace_id: null,
    name: "Urgent",
    color: "danger",
    description: "Needs attention today",
    link_count: 2,
    created_at: NOW,
    updated_at: NOW,
  },
  {
    tag_id: "tag-infra",
    uri: "cheers:tag/tag-infra",
    owner_user_id: "u-1",
    workspace_id: "ws-1",
    name: "Infra",
    color: "info",
    description: "Hosts, connectors, and deployments",
    link_count: 2,
    created_at: NOW,
    updated_at: NOW,
  },
  {
    tag_id: "tag-reading",
    uri: "cheers:tag/tag-reading",
    owner_user_id: "u-1",
    workspace_id: null,
    name: "Follow-up",
    color: "warning",
    description: "Revisit after review",
    link_count: 1,
    created_at: NOW,
    updated_at: NOW,
  },
  {
    tag_id: "tag-done",
    uri: "cheers:tag/tag-done",
    owner_user_id: "u-1",
    workspace_id: "ws-1",
    name: "Verified",
    color: "success",
    description: "Checked end-to-end",
    link_count: 1,
    created_at: NOW,
    updated_at: NOW,
  },
];

const INITIAL_LINKS: Record<string, TagLink[]> = {
  "tag-launch": [
    { link_id: "l-1", tag_id: "tag-launch", target_uri: "cheers:channel/engineering", created_by: "u-1", created_at: NOW },
    { link_id: "l-2", tag_id: "tag-launch", target_uri: "cheers:msg/019f6ddb-c09b-79f0", created_by: "u-1", created_at: NOW },
    { link_id: "l-3", tag_id: "tag-launch", target_uri: "cheers:artifact/release-checklist", created_by: "u-1", created_at: NOW },
    { link_id: "l-4", tag_id: "tag-launch", target_uri: "cheers:bot/codex-reviewer", created_by: "u-1", created_at: NOW },
  ],
  "tag-urgent": [
    { link_id: "l-5", tag_id: "tag-urgent", target_uri: "cheers:host/macbook-pro-m4", created_by: "u-1", created_at: NOW },
    { link_id: "l-6", tag_id: "tag-urgent", target_uri: "cheers:msg/019f6e01-22aa-7cc1", created_by: "u-1", created_at: NOW },
  ],
  "tag-infra": [
    { link_id: "l-7", tag_id: "tag-infra", target_uri: "cheers:host/macbook-pro-m4", created_by: "u-1", created_at: NOW },
    { link_id: "l-8", tag_id: "tag-infra", target_uri: "cheers:channel/ops", created_by: "u-1", created_at: NOW },
  ],
  "tag-reading": [
    { link_id: "l-9", tag_id: "tag-reading", target_uri: "cheers:artifact/mcp-schema-notes", created_by: "u-1", created_at: NOW },
  ],
  "tag-done": [
    { link_id: "l-10", tag_id: "tag-done", target_uri: "cheers:channel/general", created_by: "u-1", created_at: NOW },
  ],
};

function TagsPreviewApp() {
  const [tags, setTags] = useState<Tag[]>(INITIAL_TAGS);
  const [linksByTag, setLinksByTag] = useState<Record<string, TagLink[]>>(INITIAL_LINKS);
  const [selectedTagId, setSelectedTagId] = useState<string>(INITIAL_TAGS[0].tag_id);
  const [newName, setNewName] = useState("");

  const selectedTag = tags.find((t) => t.tag_id === selectedTagId) ?? null;
  const links = selectedTag ? linksByTag[selectedTag.tag_id] ?? [] : [];

  function handleCreate() {
    const name = newName.trim();
    if (!name) return;
    const id = `tag-${Date.now()}`;
    const created: Tag = {
      tag_id: id,
      uri: `cheers:tag/${id}`,
      owner_user_id: "u-1",
      workspace_id: null,
      name,
      color: "accent",
      description: "Created in preview",
      link_count: 0,
      created_at: new Date().toISOString(),
      updated_at: new Date().toISOString(),
    };
    setTags((prev) => [...prev, created]);
    setLinksByTag((prev) => ({ ...prev, [id]: [] }));
    setSelectedTagId(id);
    setNewName("");
  }

  function handleDetach(tagId: string, linkId: string) {
    setLinksByTag((prev) => ({
      ...prev,
      [tagId]: (prev[tagId] ?? []).filter((l) => l.link_id !== linkId),
    }));
    setTags((prev) =>
      prev.map((t) =>
        t.tag_id === tagId ? { ...t, link_count: Math.max(0, t.link_count - 1) } : t,
      ),
    );
  }

  function handleDelete(tagId: string) {
    const remaining = tags.filter((t) => t.tag_id !== tagId);
    setTags(remaining);
    if (selectedTagId === tagId) {
      setSelectedTagId(remaining[0]?.tag_id ?? "");
    }
  }

  return (
    <PageLayout
      title="Tags (Mock Preview)"
      description="Interactive preview with sample tags across channels, messages, artifacts, bots, and hosts."
      icon={TagIcon}
    >
      <div className="space-y-8">
        <div className="space-y-3">
          <SectionHead>Inline TagList overflow demo (maxVisible = 3)</SectionHead>
          <TagList tags={tags} maxVisible={3} />
        </div>

        <div className="flex items-center gap-2 max-w-md">
          <Input
            value={newName}
            onChange={(event) => setNewName(event.target.value)}
            placeholder="New tag name"
            aria-label="New tag name"
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                handleCreate();
              }
            }}
          />
          <Button
            action="add"
            content="iconText"
            variant="secondary"
            label="New tag"
            disabled={!newName.trim()}
            onClick={handleCreate}
          >
            <Plus aria-hidden="true" />
          </Button>
        </div>

        <div className="grid gap-6 md:grid-cols-2">
          <div className="space-y-3">
            <SectionHead>All tags ({tags.length})</SectionHead>
            <ItemList presentationLevel="medium" controlSize="regular">
              {tags.map((tag) => (
                <OperationsItem
                  key={tag.tag_id}
                  selected={tag.tag_id === selectedTagId}
                  onClick={() => setSelectedTagId(tag.tag_id)}
                  leading={
                    <Badge tone={tagTone(tag.color)} indicator>
                      {tag.name}
                    </Badge>
                  }
                  title={tag.description || `${tag.link_count} linked items`}
                  subtitle={`${tag.link_count} item${tag.link_count === 1 ? "" : "s"} · ${tag.workspace_id ? "workspace" : "personal"}`}
                  metadata={
                    <Button
                      action="delete"
                      variant="ghost"
                      controlSize="compact"
                      label="Delete"
                      onClick={(event) => {
                        event.stopPropagation();
                        handleDelete(tag.tag_id);
                      }}
                    />
                  }
                />
              ))}
            </ItemList>
          </div>

          <div className="space-y-3">
            <SectionHead>
              {selectedTag ? `Items in "${selectedTag.name}"` : "Tagged items"}
            </SectionHead>
            {links.length === 0 ? (
              <EmptyState
                icon={TagIcon}
                title="No items tagged yet"
                hint="Right-click any channel, message, or host and choose Manage tags."
              />
            ) : (
              <ItemList presentationLevel="medium" controlSize="regular">
                {links.map((link) => (
                  <OperationsItem
                    key={link.link_id}
                    title={link.target_uri}
                    subtitle={new Date(link.created_at).toLocaleString()}
                    metadata={
                      <Button
                        action="remove"
                        variant="ghost"
                        controlSize="compact"
                        label="Remove"
                        onClick={() => handleDetach(link.tag_id, link.link_id)}
                      />
                    }
                  />
                ))}
              </ItemList>
            )}
          </div>
        </div>
      </div>
    </PageLayout>
  );
}

createRoot(document.getElementById("root")!).render(
  <MemoryRouter>
    <ThemeProvider>
      <TagsPreviewApp />
    </ThemeProvider>
  </MemoryRouter>,
);
