import { useState } from "react";
import { useNavigate } from "react-router";
import {
  addDays,
  api,
  ApiError,
  Card,
  Form,
  PageHead,
  Stack,
  t,
  today,
  withParams,
  type Option,
  type Page,
  type Values,
} from "../../kit";
import { startDownload } from "./parts.tsx";

const exportUrl = "/api/v1/exports/time-entries";

function defaults() {
  const end = today();
  return {
    format: "csv",
    start_date: addDays(end, -30),
    end_date: end,
    user_id: null as Option | null,
    client_id: null as Option | null,
    project_id: null as Option | null,
    task_id: null as Option | null,
    billable: "all",
    source: "all",
    tags: "",
  };
}

function chosen(value: unknown): number | undefined {
  if (value === null || value === undefined || value === "") return undefined;
  if (typeof value === "object" && value !== null && "value" in value) return Number((value as Option).value);
  return Number(value);
}

export default function ExportTime() {
  const navigate = useNavigate();
  const [formKey, setFormKey] = useState(0);
  const [format, setFormat] = useState("csv");

  const submit = async (values: Values) => {
    const start = String(values.start_date ?? "");
    const end = String(values.end_date ?? "");
    if (!start || !end) throw new ApiError(422, t("Please select both start and end dates."), "", { start_date: t("Please fill in this field.") });
    if (start > end) throw new ApiError(422, t("Start date must be before or equal to end date."), "", { end_date: t("Start date must be before or equal to end date.") });
    const url = withParams(exportUrl, {
      format: String(values.format ?? "csv") === "excel" ? "excel" : "csv",
      start_date: start,
      end_date: end,
      user_id: chosen(values.user_id),
      client_id: chosen(values.client_id),
      project_id: chosen(values.project_id),
      task_id: chosen(values.task_id),
      billable: values.billable === "yes" || values.billable === "no" ? String(values.billable) : "all",
      source: values.source && values.source !== "all" ? String(values.source) : "all",
      tags: typeof values.tags === "string" ? values.tags.trim() : "",
    });
    startDownload(url);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Export Time Entries")}
        sub={t("Choose filters and download a detailed time export as CSV or Excel.")}
        back={{ to: "/exchange", label: t("Import/Export") }}
      />
      <Card title={t("Filters and Format")}>
        <Form
          key={formKey}
          fields={[
            {
              name: "format",
              label: t("Export format"),
              type: "choice",
              required: true,
              options: [
                { value: "csv", label: t("CSV") },
                { value: "excel", label: t("Excel (.xlsx)") },
              ],
            },
            { name: "start_date", label: t("Start Date"), type: "date", required: true },
            { name: "end_date", label: t("End Date"), type: "date", required: true },
            {
              name: "user_id",
              label: t("User"),
              type: "search",
              help: t("Leave empty for all people you may export."),
              load: async (q) =>
                (await api.get<{ items: { id: number; username: string; name: string }[] }>("/api/v1/users/choices", { q })).items.map((u) => ({
                  value: u.id,
                  label: u.name || u.username,
                })),
            },
            {
              name: "client_id",
              label: t("Client"),
              type: "search",
              load: async (q) =>
                (await api.get<Page<{ id: number; name: string }>>("/api/v1/clients", { q, per_page: 20 })).items.map((c) => ({
                  value: c.id,
                  label: c.name,
                })),
            },
            {
              name: "project_id",
              label: t("Project"),
              type: "search",
              load: async (q) =>
                (await api.get<Page<{ id: number; name: string }>>("/api/v1/projects", { q, per_page: 20 })).items.map((p) => ({
                  value: p.id,
                  label: p.name,
                })),
            },
            {
              name: "task_id",
              label: t("Task"),
              type: "search",
              load: async (q) =>
                (await api.get<Page<{ id: number; name: string }>>("/api/v1/tasks", { q, per_page: 20 })).items.map((task) => ({
                  value: task.id,
                  label: task.name,
                })),
            },
            {
              name: "billable",
              label: t("Billable Status"),
              type: "choice",
              options: [
                { value: "all", label: t("All Entries") },
                { value: "yes", label: t("Billable Only") },
                { value: "no", label: t("Non-Billable Only") },
              ],
            },
            {
              name: "source",
              label: t("Entry Source"),
              type: "choice",
              options: [
                { value: "all", label: t("All Sources") },
                { value: "manual", label: t("Manual Entries") },
                { value: "auto", label: t("Timer Entries") },
                { value: "api", label: t("API") },
                { value: "agent", label: t("Agent") },
              ],
            },
            { name: "tags", label: t("Tags (comma-separated)"), type: "text", placeholder: t("e.g., development, meeting, urgent") },
          ]}
          values={defaults()}
          onChange={(values) => setFormat(String(values.format ?? "csv"))}
          submitLabel={format === "excel" ? t("Export to Excel") : t("Export to CSV")}
          cancelLabel={t("Reset Filters")}
          onCancel={() => {
            setFormat("csv");
            setFormKey((value) => value + 1);
          }}
          noGuard
          onSubmit={submit}
        />
        <p className="muted">
          {t("The file will be downloaded with a filename that shows the date range and the filters. People who may not see prices get no rate columns.")}
        </p>
      </Card>
      <Card title={t("Export Preview")}>
        <p>{t("The file has one row for each finished time entry, with its number, date, user, e-mail, client, project, task, start and end time, duration, notes, tags, source, billable flag and, for people who may see them, the billable rate and cost rate.")}</p>
        <div className="row">
          <button type="button" className="btn quiet" onClick={() => void navigate("/exchange")}>{t("Back to Import/Export")}</button>
        </div>
      </Card>
    </Stack>
  );
}
