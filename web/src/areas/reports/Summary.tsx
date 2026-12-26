import { useQuery } from "@tanstack/react-query";
import {
  api,
  BarChart,
  Card,
  Data,
  ErrorBox,
  Grid,
  Hours,
  LineChart,
  Loading,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
} from "../../kit";
import { ExportLinks, REPORTS_API, SavedViews } from "./parts.tsx";
import type { SummaryPage } from "./types/index.ts";

export default function SummaryReportPage() {
  const report = useQuery({
    queryKey: ["reports", "summary-page"],
    queryFn: () => api.get<SummaryPage>(`${REPORTS_API}/summary-page`),
  });
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Summary Report")} sub={t("Today, this week, this month and the top projects")} back={{ to: "/reports", label: t("Reports") }} />
      <ErrorBox error={report.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Today")} value={<Hours hours={data.today_hours} />} />
            <StatTile label={t("Last 7 days")} value={<Hours hours={data.week_hours} />} />
            <StatTile label={t("Last 30 days")} value={<Hours hours={data.month_hours} />} />
            <StatTile label={t("Top projects")} value={<Num value={data.top_projects.length} />} />
          </Grid>
          <Card title={t("Summary Report")} actions={<ExportLinks base={`${REPORTS_API}/summary`} query="" />}>
            {data.top_projects.length === 0 ? (
              <p className="muted">{t("No time entries in the last 30 days.")}</p>
            ) : (
              <Stack gap="large">
                <BarChart
                  label={t("Time by project (last 30 days)")}
                  categories={data.top_projects.map((p) => p.project_name)}
                  series={[{ name: t("Hours"), values: data.top_projects.map((p) => p.hours) }]}
                  format={(value) => t("{hours} h", { hours: value })}
                />
                <div className="table-wrap">
                  <table className="cards">
                    <thead>
                      <tr>
                        <th scope="col">{t("Project")}</th>
                        <th scope="col" className="end">{t("Total Hours")}</th>
                        <th scope="col" className="end">{t("Entries")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {data.top_projects.map((p) => (
                        <tr key={p.project_id}>
                          <td data-label={t("Project")}><Data>{p.project_name}</Data></td>
                          <td data-label={t("Total Hours")} className="end"><Hours hours={p.hours} /></td>
                          <td data-label={t("Entries")} className="end"><Num value={p.entries} /></td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </Stack>
            )}
          </Card>
          <Card title={t("Daily trend (last 14 days)")}>
            <LineChart
              label={t("Daily hours")}
              categories={data.daily_trends.map((d) => d.date)}
              series={[{ name: t("Hours"), values: data.daily_trends.map((d) => d.hours) }]}
              format={(value) => t("{hours} h", { hours: value })}
            />
          </Card>
          <SavedViews report="summary" params={{}} onApply={() => undefined} />
        </>
      )}
    </Stack>
  );
}
