import { apiJson } from "./client";

export interface ActivityStackType {
  id: string;
  channel_id: string | null;
  key: string;
  label: string;
  color_tone: "neutral" | "accent" | "success" | "warning" | "danger" | string;
  icon: string;
  recommended_meta_keys: string[];
  is_default: boolean;
  created_by: string | null;
  created_at: string;
}

export interface ActivityStack {
  id: string;
  channel_id: string;
  canvas_id: string | null;
  type_key: string;
  title: string;
  status: "active" | "blocked" | "done" | "archived" | string;
  meta: Record<string, unknown>;
  revision: number;
  created_by: string;
  created_by_type: "human" | "bot" | string;
  updated_by: string;
  updated_by_type: "human" | "bot" | string;
  created_at: string;
  updated_at: string;
}

export interface ActivityStackCanvas {
  id: string;
  channel_id: string;
  title: string;
  meta: Record<string, unknown>;
  created_by: string | null;
  created_at: string;
  updated_at: string;
}

export interface ActivityStackItem {
  id: string;
  stack_id: string;
  channel_id: string;
  node_kind: "message" | "trace" | "artifact" | "discussion" | "session" | "note" | string;
  target_id: string;
  title_override: string | null;
  meta: Record<string, unknown>;
  attribution_source: "manual" | "ai_tool" | "auto" | string;
  position: number;
  created_by: string;
  created_by_type: "human" | "bot" | string;
  created_at: string;
}

export interface ActivityStackLink {
  id: string;
  channel_id: string;
  source_item_id: string;
  target_item_id: string;
  relation: string;
  meta: Record<string, unknown>;
  created_by: string;
  created_by_type: "human" | "bot" | string;
  created_at: string;
}

export interface ChannelStacksSnapshot {
  canvases: ActivityStackCanvas[];
  types: ActivityStackType[];
  stacks: ActivityStack[];
  items: ActivityStackItem[];
  links: ActivityStackLink[];
}

const base = (channelId: string) =>
  `/channels/${encodeURIComponent(channelId)}/activity-stacks`;

export const listActivityStacks = (channelId: string) =>
  apiJson<ChannelStacksSnapshot>(base(channelId));

export const createActivityStackType = (
  channelId: string,
  input: {
    key: string;
    label: string;
    color_tone?: string;
    icon?: string;
    recommended_meta_keys?: string[];
  },
) =>
  apiJson<{ type: ActivityStackType }>(`${base(channelId)}/types`, {
    method: "POST",
    body: JSON.stringify(input),
  });

export const createActivityStackCanvas = (
  channelId: string,
  input: { title: string; meta?: Record<string, unknown> },
) =>
  apiJson<{ canvas: ActivityStackCanvas }>(`${base(channelId)}/canvases`, {
    method: "POST",
    body: JSON.stringify(input),
  });

export const deleteActivityStackType = (channelId: string, key: string) =>
  apiJson<{ ok: boolean }>(`${base(channelId)}/types/${encodeURIComponent(key)}`, {
    method: "DELETE",
  });

export const createActivityStack = (
  channelId: string,
  input: {
    type_key: string;
    title: string;
    canvas_id?: string;
    status?: string;
    meta?: Record<string, unknown>;
  },
) =>
  apiJson<{ stack: ActivityStack }>(base(channelId), {
    method: "POST",
    body: JSON.stringify(input),
  });

export const updateActivityStack = (
  channelId: string,
  stackId: string,
  input: {
    title?: string;
    status?: string;
    type_key?: string;
    meta_patch?: Record<string, unknown>;
    meta?: Record<string, unknown>;
    expected_revision?: number;
  },
) =>
  apiJson<{ stack: ActivityStack }>(`${base(channelId)}/${encodeURIComponent(stackId)}`, {
    method: "PATCH",
    body: JSON.stringify(input),
  });

export const deleteActivityStack = (channelId: string, stackId: string) =>
  apiJson<{ ok: boolean }>(`${base(channelId)}/${encodeURIComponent(stackId)}`, {
    method: "DELETE",
  });

export const attachActivityStackItem = (
  channelId: string,
  stackId: string,
  input: {
    node_kind: string;
    target_id: string;
    title_override?: string;
    meta?: Record<string, unknown>;
    attribution_source?: "manual" | "ai_tool" | "auto";
  },
) =>
  apiJson<{ item: ActivityStackItem }>(
    `${base(channelId)}/${encodeURIComponent(stackId)}/items`,
    {
      method: "POST",
      body: JSON.stringify(input),
    },
  );

export const detachActivityStackItem = (
  channelId: string,
  stackId: string,
  itemId: string,
) =>
  apiJson<{ ok: boolean }>(
    `${base(channelId)}/${encodeURIComponent(stackId)}/items/${encodeURIComponent(itemId)}`,
    { method: "DELETE" },
  );

export const linkActivityStackNodes = (
  channelId: string,
  input: {
    source_item_id: string;
    target_item_id: string;
    relation: string;
    meta?: Record<string, unknown>;
  },
) =>
  apiJson<{ link: ActivityStackLink }>(`${base(channelId)}/links`, {
    method: "POST",
    body: JSON.stringify(input),
  });

export const unlinkActivityStackNodes = (channelId: string, linkId: string) =>
  apiJson<{ ok: boolean }>(`${base(channelId)}/links/${encodeURIComponent(linkId)}`, {
    method: "DELETE",
  });
