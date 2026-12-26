import { useSearchParams } from "react-router";
import {
  api,
  Badge,
  Card,
  Data,
  DataTable,
  DateText,
  Hours,
  PageHead,
  Stack,
  t,
  type Page,
} from "../../kit";
import {
  choiceOptions,
  ExportLinks,
  REPORTS_API,
  SavedViews,
  useOptions,
} from "./parts.tsx";
import type { TimeEntriesReport, TimeEntryRow } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "user_id", "project_id", "client_id", "task_id", "billed", "billable", "source", "tags"];

export default function TimeEntriesReportPage() {
  const options = useOptions();
  const o = options.data;
  const [address, setAddress] = useSearchParams();
  const filters: Record<string, string> = {};
  for (const key of KEYS) {
    const value = address.get(key);
    if (value) filters[key] = value;
  }
  const query = new URLSearchParams(filters).toString();
  return (
    <Stack gap="large">
      <PageHead title={t("Time Entries Report")} sub={t("All time entries with date, project, task, billed and client")} back={{ to: "/reports", label: t("Reports") }} />
      <Card
        title={t("Time Entries")}
        actions={<ExportLinks base={`${REPORTS_API}/time-entries`} query={query} />}
      >
        <DataTable<TimeEntryRow>
          id="report-time-entries"
          search={false}
          load={async (params) => {
            const reply = await api.get<TimeEntriesReport>(`${REPORTS_API}/time-entries`, params);
            const page: Page<TimeEntryRow> = { items: reply.items, total: reply.total, page: reply.page, per_page: reply.per_page };
            return page;
          }}
          filters={[
            { name: "start_date", label: t("Start Date"), type: "date" },
            { name: "end_date", label: t("End Date"), type: "date" },
            ...(o?.can_view_all
              ? [{ name: "user_id", label: t("User"), options: choiceOptions(o.users) }]
              : []),
            { name: "project_id", label: t("Project"), options: o ? choiceOptions(o.projects) : [] },
            { name: "client_id", label: t("Client"), options: o ? choiceOptions(o.clients) : [] },
            { name: "task_id", label: t("Task"), options: o ? choiceOptions(o.tasks) : [] },
            {
              name: "billed",
              label: t("Billed"),
              options: [
                { value: "yes", label: t("Yes") },
                { value: "no", label: t("No") },
              ],
            },
          ]}
          columns={[
            { id: "work_date", label: t("Date"), render: (row) => <DateText value={row.work_date} /> },
            { id: "duration", label: t("Duration"), end: true, render: (row) => <Hours seconds={row.duration_seconds} /> },
            { id: "user", label: t("User"), render: (row) => <Data>{row.user_name}</Data> },
            { id: "project", label: t("Project"), render: (row) => (row.project_name ? <Data>{row.project_name}</Data> : <span className="muted">{t("No project")}</span>) },
            { id: "task", label: t("Task"), render: (row) => (row.task_name ? <Data>{row.task_name}</Data> : "—") },
            { id: "notes", label: t("Notes"), render: (row) => (row.notes ? <Data>{row.notes}</Data> : "—") },
            { id: "billed", label: t("Billed"), render: (row) => <Badge tone={row.billed ? "good" : "neutral"}>{row.billed ? t("Yes") : t("No")}</Badge> },
            { id: "client", label: t("Client"), render: (row) => (row.client_name ? <Data>{row.client_name}</Data> : "—") },
          ]}
          empty={{ title: t("No time entries found"), text: t("Change the filters or log time first.") }}
        />
      </Card>
      <SavedViews report="time-entries" params={filters} onApply={(next) => setAddress(new URLSearchParams(next), { replace: true })} />
    </Stack>
  );
}
