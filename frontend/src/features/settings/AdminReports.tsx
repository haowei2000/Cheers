import { AsyncContent } from "@/components/ui/async-content";
import { useEffect, useState } from "react";
import { EmptyState } from "@/components/ui/empty-state";
import toast from "react-hot-toast";
import { listReports, updateReport, type ContentReport } from "@/api/reports";
import { Badge } from "@/components/ui/badge";
import { ButtonGroup } from "@/components/ui/button-group";
import { controlIconClasses } from "@/components/ui/control-size";
import { IconButton } from "@/components/ui/icon-button";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { SettingsCard } from "@/components/ui/settings-card";
import { Check, Eye, ShieldAlert, X } from "@/components/icons/actions/action-icons";

export function AdminReports() {
  const [reports, setReports] = useState<ContentReport[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const reload = async () => {
    setLoading(true);
    try { setReports(await listReports()); setLoadError(null); }
    catch (error) { setLoadError(error instanceof Error ? error.message : "Couldn't load reports"); }
    finally { setLoading(false); }
  };
  useEffect(() => { void reload(); }, []);

  async function setStatus(report: ContentReport, status: "reviewing" | "resolved" | "dismissed") {
    try {
      await updateReport(report.report_id, status);
      await reload();
    } catch (error) { toast.error(error instanceof Error ? error.message : "Couldn't update report"); }
  }

  return (
    <SettingsCard
      title="Reported content"
      description="Review user and message reports. IDs remain available for audit without exposing unrelated channel content."
    >
      <AsyncContent loading={loading} error={loadError} onRetry={() => void reload()}>
      <ItemList presentationLevel="medium" controlSize="regular">
        {!loading && reports.length === 0 && <EmptyState icon={ShieldAlert} title="No reports" className="py-4" />}
        {reports.map((report) => (
        <OperationsItem key={report.report_id}
        title={<span title={`${report.reason} · ${report.target_type} · ${report.target_id}${report.channel_id ? ` · Channel ${report.channel_id}` : ""}${report.details ? ` · ${report.details}` : ""}`}>
          {report.reason} · {report.target_type}
        </span>}
        status={<Badge tone={report.status === "resolved" ? "success" : report.status === "dismissed" ? "neutral" : "warning"} indicator={report.status === "reviewing"}>{report.status}</Badge>}
        actions={
          <ButtonGroup label={`Actions for report ${report.report_id}`} controlSize="compact">
            <IconButton label={`Review report ${report.report_id}`} onClick={() => void setStatus(report, "reviewing")}>
              <Eye className={controlIconClasses.compact} />
            </IconButton>
            <IconButton label={`Resolve report ${report.report_id}`} tone="success" onClick={() => void setStatus(report, "resolved")}>
              <Check className={controlIconClasses.compact} />
            </IconButton>
            <IconButton label={`Dismiss report ${report.report_id}`} onClick={() => void setStatus(report, "dismissed")}>
              <X className={controlIconClasses.compact} />
            </IconButton>
          </ButtonGroup>
        }
      />
        ))}
      </ItemList>
      </AsyncContent>
    </SettingsCard>
  );
}
