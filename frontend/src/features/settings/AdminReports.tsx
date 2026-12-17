import { AsyncContent } from "@/components/ui/async-content";
import { useCallback, useEffect, useState } from "react";
import { EmptyState } from "@/components/ui/empty-state";
import toast from "react-hot-toast";
import {
  deleteReportedMessage,
  listReports,
  updateReport,
  type ContentReport,
} from "@/api/reports";
import { Badge } from "@/components/ui/badge";
import { ButtonGroup } from "@/components/ui/button-group";
import { CollectionConfirmationItem } from "@/components/ui/collection-manager";
import { controlIconClasses } from "@/components/ui/control-size";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { SettingsCard } from "@/components/ui/settings-card";
import { useUserSocket } from "@/features/chat/hooks/useUserSocket";
import { Check, Eye, Pencil, Save, ShieldAlert, Trash2, X } from "@/components/icons/actions/action-icons";

export function AdminReports() {
  const [reports, setReports] = useState<ContentReport[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draftResolution, setDraftResolution] = useState("");
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const next = await listReports();
      setReports(next);
      setLoadError(null);
      window.dispatchEvent(new CustomEvent("cheers:reports-updated", { detail: next }));
    } catch (error) {
      setLoadError(error instanceof Error ? error.message : "Couldn't load reports");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  useUserSocket((frameType, raw) => {
    if (frameType !== "notification") return;
    const payload = raw as { kind?: string } | null;
    if (payload?.kind === "safety_report") {
      void reload();
    }
  });

  function beginEditNote(report: ContentReport) {
    setDeletingId(null);
    setEditingId(report.report_id);
    setDraftResolution(report.resolution ?? "");
  }

  function cancelEditNote() {
    setEditingId(null);
    setDraftResolution("");
  }

  async function saveNote(report: ContentReport) {
    setBusyId(report.report_id);
    try {
      const nextStatus = report.status === "open" ? "reviewing" : report.status;
      await updateReport(report.report_id, nextStatus, draftResolution);
      toast.success("Resolution note saved");
      cancelEditNote();
      await reload();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Couldn't save resolution note");
    } finally {
      setBusyId(null);
    }
  }

  async function setStatus(
    report: ContentReport,
    status: "reviewing" | "resolved" | "dismissed"
  ) {
    setBusyId(report.report_id);
    try {
      const resolutionToSend =
        editingId === report.report_id ? draftResolution : undefined;
      await updateReport(report.report_id, status, resolutionToSend);
      if (editingId === report.report_id) {
        cancelEditNote();
      }
      await reload();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Couldn't update report");
    } finally {
      setBusyId(null);
    }
  }

  async function removeMessage(report: ContentReport) {
    setBusyId(report.report_id);
    try {
      const result = await deleteReportedMessage(report.report_id);
      toast.success(
        result.already_deleted ? "Message was already removed" : "Reported message removed"
      );
      setDeletingId(null);
      await reload();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Couldn't remove reported message");
    } finally {
      setBusyId(null);
    }
  }

  return (
    <SettingsCard
      title="Reported content"
      description="Review user and message reports. IDs remain available for audit without exposing unrelated channel content."
    >
      <AsyncContent loading={loading} error={loadError} onRetry={() => void reload()}>
        <ItemList presentationLevel="max" controlSize="regular">
          {!loading && reports.length === 0 && (
            <EmptyState icon={ShieldAlert} title="No reports" className="py-4" />
          )}
          {reports.map((report) => {
            const busy = busyId === report.report_id;
            const editing = editingId === report.report_id;
            const deleting = deletingId === report.report_id;
            const targetSummary = [
              `${report.target_type} ${report.target_id}`,
              report.channel_id ? `Channel ${report.channel_id}` : null,
              report.details || null,
            ]
              .filter(Boolean)
              .join(" · ");

            if (deleting) {
              return (
                <CollectionConfirmationItem
                  key={report.report_id}
                  title={`${report.reason} · ${report.target_type}`}
                  description="Removes the reported message for all channel members. The report record stays intact for audit."
                  action="delete"
                  prompt="Remove reported message?"
                  busy={busy}
                  onCancel={() => setDeletingId(null)}
                  onConfirm={() => void removeMessage(report)}
                />
              );
            }

            return (
              <div key={report.report_id} className="space-y-2">
                <OperationsItem
                  title={
                    <span title={targetSummary}>
                      {report.reason} · {report.target_type}
                    </span>
                  }
                  subtitle={targetSummary}
                  metadata={
                    report.resolution ? `Resolution: ${report.resolution}` : undefined
                  }
                  status={
                    <span className="flex items-center gap-2">
                      <Badge
                        tone={
                          report.status === "resolved"
                            ? "success"
                            : report.status === "dismissed"
                              ? "neutral"
                              : "warning"
                        }
                        indicator={report.status === "reviewing"}
                      >
                        {report.status}
                      </Badge>
                      {report.target_type === "message" && report.target_deleted && (
                        <Badge tone="neutral">Message removed</Badge>
                      )}
                    </span>
                  }
                  actions={
                    editing ? (
                      <ButtonGroup
                        label={`Resolution note actions for report ${report.report_id}`}
                        controlSize="compact"
                      >
                        <IconButton
                          label={`Save resolution note for report ${report.report_id}`}
                          tone="success"
                          disabled={busy}
                          onClick={() => void saveNote(report)}
                        >
                          <Save className={controlIconClasses.compact} />
                        </IconButton>
                        <IconButton
                          label={`Cancel editing resolution note for report ${report.report_id}`}
                          disabled={busy}
                          onClick={cancelEditNote}
                        >
                          <X className={controlIconClasses.compact} />
                        </IconButton>
                      </ButtonGroup>
                    ) : (
                      <ButtonGroup
                        label={`Actions for report ${report.report_id}`}
                        controlSize="compact"
                      >
                        <IconButton
                          label={`Review report ${report.report_id}`}
                          disabled={busy}
                          onClick={() => void setStatus(report, "reviewing")}
                        >
                          <Eye className={controlIconClasses.compact} />
                        </IconButton>
                        <IconButton
                          label={`Edit resolution note for report ${report.report_id}`}
                          disabled={busy}
                          onClick={() => beginEditNote(report)}
                        >
                          <Pencil className={controlIconClasses.compact} />
                        </IconButton>
                        {report.target_type === "message" && !report.target_deleted && (
                          <IconButton
                            label={`Remove reported message for report ${report.report_id}`}
                            tone="danger"
                            disabled={busy}
                            onClick={() => {
                              setEditingId(null);
                              setDeletingId(report.report_id);
                            }}
                          >
                            <Trash2 className={controlIconClasses.compact} />
                          </IconButton>
                        )}
                        <IconButton
                          label={`Resolve report ${report.report_id}`}
                          tone="success"
                          disabled={busy}
                          onClick={() => void setStatus(report, "resolved")}
                        >
                          <Check className={controlIconClasses.compact} />
                        </IconButton>
                        <IconButton
                          label={`Dismiss report ${report.report_id}`}
                          disabled={busy}
                          onClick={() => void setStatus(report, "dismissed")}
                        >
                          <X className={controlIconClasses.compact} />
                        </IconButton>
                      </ButtonGroup>
                    )
                  }
                />
                {editing && (
                  <div className="px-2 pb-2">
                    <Input
                      controlSize="compact"
                      value={draftResolution}
                      onChange={(event) => setDraftResolution(event.target.value)}
                      placeholder="Add non-sensitive resolution note (e.g. removed message, warned user)"
                      aria-label={`Resolution note for report ${report.report_id}`}
                      disabled={busy}
                      onKeyDown={(event) => {
                        if (event.key === "Enter") {
                          event.preventDefault();
                          void saveNote(report);
                        } else if (event.key === "Escape") {
                          event.preventDefault();
                          cancelEditNote();
                        }
                      }}
                    />
                  </div>
                )}
              </div>
            );
          })}
        </ItemList>
      </AsyncContent>
    </SettingsCard>
  );
}
