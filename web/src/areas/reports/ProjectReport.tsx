import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  ErrorBox,
  Grid,
  Hours,
  Loading,
  Money,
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
import type { ProjectReport } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "project_id", "user_id"];

export default function ProjectReportPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "project", query],
    queryFn: () => api.get<ProjectReport>(`${REPORTS_API}/project`, params),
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
      <PageHead title={t("Project Report")} sub={t("Hours, costs and value by project")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={(v: Values) => setFilters(v)} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Total Hours")} value={<Hours hours={data.summary.total_hours} />} />
            <StatTile label={t("Billable Hours")} value={<Hours hours={data.summary.billable_hours} />} />
            <StatTile label={t("Billable Amount")} value={<Money value={data.summary.total_billable_amount} />} />
            <StatTile label={t("Total Value")} value={<Money value={data.summary.total_project_value} />} />
          </Grid>
          <Card title={t("Projects")} actions={<ExportLinks base={`${REPORTS_API}/project`} query={query} />}>
            {data.projects_data.length === 0 ? (
              <p className="muted">{t("No time entries in this period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col" className="end">{t("Total Hours")}</th>
                      <th scope="col" className="end">{t("Billable Hours")}</th>
                      <th scope="col" className="end">{t("Hourly Rate")}</th>
                      <th scope="col" className="end">{t("Billable Amount")}</th>
                      <th scope="col" className="end">{t("Total Costs")}</th>
                      <th scope="col" className="end">{t("Total Value")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.projects_data.map((p) => (
                      <tr key={`${p.id ?? "client"}-${p.name}`}>
                        <td data-label={t("Project")}><Data>{p.name}</Data></td>
                        <td data-label={t("Client")}>{p.client ? <Data>{p.client}</Data> : "—"}</td>
                        <td data-label={t("Total Hours")} className="end"><Hours hours={p.total_hours} /></td>
                        <td data-label={t("Billable Hours")} className="end"><Hours hours={p.billable_hours} /></td>
                        <td data-label={t("Hourly Rate")} className="end"><Money value={p.hourly_rate} /></td>
                        <td data-label={t("Billable Amount")} className="end"><Money value={p.billable_amount} /></td>
                        <td data-label={t("Total Costs")} className="end"><Money value={p.total_costs} /></td>
                        <td data-label={t("Total Value")} className="end"><Money value={p.total_value} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="project" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
