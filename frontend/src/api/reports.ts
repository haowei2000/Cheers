import { apiJson } from "./client";

export interface ContentReport {
  report_id: string;
  reporter_id: string;
  target_type: "message" | "user";
  target_id: string;
  channel_id?: string | null;
  reason: string;
  details?: string | null;
  status: "open" | "reviewing" | "resolved" | "dismissed";
  resolution?: string | null;
  resolved_by?: string | null;
  target_deleted?: boolean;
  created_at?: string | null;
  resolved_at?: string | null;
}

export const listReports = () => apiJson<ContentReport[]>("/admin/reports");

export async function updateReport(
  reportId: string,
  status: "reviewing" | "resolved" | "dismissed",
  resolution?: string
): Promise<void> {
  await apiJson(`/admin/reports/${reportId}`, {
    method: "PATCH",
    body: JSON.stringify({ status, resolution }),
  });
}

export interface DeleteReportedMessageResponse {
  deleted: boolean;
  already_deleted: boolean;
  msg_id: string;
  channel_id: string;
}

export async function deleteReportedMessage(
  reportId: string
): Promise<DeleteReportedMessageResponse> {
  return apiJson<DeleteReportedMessageResponse>(
    `/admin/reports/${reportId}/message`,
    { method: "DELETE" }
  );
}
