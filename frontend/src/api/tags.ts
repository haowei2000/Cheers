import { apiJson } from "./client";

/** Mirrors `server/src/api/tags.rs::TagDto`. */
export interface Tag {
  tag_id: string;
  uri: string;
  owner_user_id: string;
  workspace_id: string | null;
  name: string;
  color: string;
  description: string | null;
  link_count: number;
  created_at: string;
  updated_at: string;
}

/** Mirrors `server/src/api/tags.rs::TagLinkDto`. */
export interface TagLink {
  link_id: string;
  tag_id: string;
  target_uri: string;
  created_by: string | null;
  created_at: string;
}

export interface CreateTagPayload {
  name: string;
  color?: string;
  description?: string;
  workspace_id?: string | null;
}

export interface UpdateTagPayload {
  name?: string;
  color?: string;
  description?: string;
}

export async function listTags(workspaceId?: string): Promise<Tag[]> {
  const qs = workspaceId
    ? `?workspace_id=${encodeURIComponent(workspaceId)}`
    : "";
  const result = await apiJson<{ tags: Tag[] }>(`/tags${qs}`);
  return result.tags ?? [];
}

export async function createTag(payload: CreateTagPayload): Promise<Tag> {
  return apiJson<Tag>("/tags", {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

export async function updateTag(
  tagId: string,
  payload: UpdateTagPayload,
): Promise<Tag> {
  return apiJson<Tag>(`/tags/${encodeURIComponent(tagId)}`, {
    method: "PATCH",
    body: JSON.stringify(payload),
  });
}

export async function deleteTag(tagId: string): Promise<void> {
  await apiJson(`/tags/${encodeURIComponent(tagId)}`, { method: "DELETE" });
}

export async function listTagLinks(tagId: string): Promise<TagLink[]> {
  const result = await apiJson<{ tag_id: string; links: TagLink[] }>(
    `/tags/${encodeURIComponent(tagId)}/links`,
  );
  return result.links ?? [];
}

export async function attachTag(
  tagId: string,
  targetUri: string,
): Promise<TagLink> {
  return apiJson<TagLink>(`/tags/${encodeURIComponent(tagId)}/links`, {
    method: "POST",
    body: JSON.stringify({ target_uri: targetUri }),
  });
}

export async function detachTag(
  tagId: string,
  targetUri: string,
): Promise<void> {
  await apiJson(
    `/tags/${encodeURIComponent(tagId)}/links?target_uri=${encodeURIComponent(targetUri)}`,
    { method: "DELETE" },
  );
}

export async function listTagsByTarget(targetUri: string): Promise<Tag[]> {
  const result = await apiJson<{ target_uri: string; tags: Tag[] }>(
    `/tags/by-target?target_uri=${encodeURIComponent(targetUri)}`,
  );
  return result.tags ?? [];
}

/** Batch load visible tags for up to 200 CheersUris in one request. */
export async function listTagsByTargets(
  targetUris: string[],
): Promise<Record<string, Tag[]>> {
  const unique = [...new Set(targetUris.filter(Boolean))];
  if (unique.length === 0) return {};
  const result = await apiJson<{ tags_by_target: Record<string, Tag[]> }>(
    "/tags/by-targets",
    {
      method: "POST",
      body: JSON.stringify({ target_uris: unique }),
    },
  );
  return result.tags_by_target ?? {};
}
