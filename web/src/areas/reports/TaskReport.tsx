import { useQuery } from "@tanstack/react-query";
import {
  api,
  Badge,
  Card,
  Data,
  DateText,
  ErrorBox,
  Grid,
  Hours,
  Loading,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  type Field,
  type Values,
} from "../../kit";
import {
  choiceOptions,
  dateFields,
  ExportLinks,
  FilterCard,
  REPORTS_API,
  SavedViews,
  useAddressFilters,
  useOptions,
} from "./parts.tsx";
import type { TaskReport } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "project_id", "user_id"];

export default function TaskReportPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "task", query],
    queryFn: () => api.get<TaskReport>(`${REPORTS_API}/task`, params),
  });
  const o = options.data;
  const fields: Field[] = [
    ...dateFields(o),
    ...(o
      ? [
          { name: "project_id", label: t("Project"), type: "choice", options: choiceOptions(o.projects) } as Field,
          ...(o.can_view_all
            ? [{ name: "user_id", label: t("User"), type: "choice", options: choiceOptions(o.users) } as Field]
            : []),
        ]
      : []),
  ];
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Task Report")} sub={t("Tasks with time entries in the chosen period")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={(v: Values) => setFilters(v)} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Tasks")} value={<Num value={data.summary.tasks_count} />} />
            <StatTile label={t("Total Hours")} value={<Hours hours={data.summary.total_hours} />} />
          </Grid>
          <Card title={t("Tasks")} actions={<ExportLinks base={`${REPORTS_API}/task`} query={query} />}>
            {data.rows.length === 0 ? (
              <p className="muted">{t("No tasks with time entries in this period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Task")}</th>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col">{t("Status")}</th>
                      <th scope="col">{t("Completed At")}</th>
                      <th scope="col" className="end">{t("Hours")}</th>
                      <th scope="col" className="end">{t("Entries")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.rows.map((row) => (
                      <tr key={row.task_id}>
                        <td data-label={t("Task")}><Data>{row.task_name}</Data></td>
                        <td data-label={t("Project")}><Data>{row.project_name}</Data></td>
                        <td data-label={t("Status")}>
                          <Badge tone={row.status === "done" ? "good" : "neutral"}><Data>{row.status.replaceAll("_", " ")}</Data></Badge>
                        </td>
                        <td data-label={t("Completed At")}><DateText value={row.completed_at} /></td>
                        <td data-label={t("Hours")} className="end"><Hours hours={row.hours} /></td>
                        <td data-label={t("Entries")} className="end"><Num value={row.entries_count} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="task" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
