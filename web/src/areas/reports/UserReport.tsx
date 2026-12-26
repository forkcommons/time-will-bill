import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  ErrorBox,
  Grid,
  Hours,
  Loading,
  Num,
  PageHead,
  Row,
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
import type { UserReport } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "user_id", "project_id"];

export default function UserReportPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "user", query],
    queryFn: () => api.get<UserReport>(`${REPORTS_API}/user`, params),
  });
  const o = options.data;
  const fields: Field[] = [
    ...dateFields(o),
    ...(o
      ? [
          ...(o.can_view_all
            ? [{ name: "user_id", label: t("User"), type: "choice", options: choiceOptions(o.users) } as Field]
            : []),
          { name: "project_id", label: t("Project"), type: "choice", options: choiceOptions(o.projects) } as Field,
        ]
      : []),
  ];
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("User Report")} sub={t("Hours, billable hours and overtime by person")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={(v: Values) => setFilters(v)} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Total Hours")} value={<Hours hours={data.summary.total_hours} />} />
            <StatTile label={t("Billable Hours")} value={<Hours hours={data.summary.billable_hours} />} />
            <StatTile label={t("Users")} value={<Num value={data.summary.users_count} />} />
            <StatTile label={t("Projects")} value={<Num value={data.summary.projects_count} />} />
          </Grid>
          <Card
            title={t("Users")}
            actions={
              <Row>
                <ExportLinks base={`${REPORTS_API}/user`} query={query} />
                <a
                  className="btn quiet"
                  href={`${REPORTS_API}/user/entries.xlsx${query ? `?${query}` : ""}`}
                  download
                >
                  {t("Export entries (Excel)")}
                </a>
              </Row>
            }
          >
            {data.rows.length === 0 ? (
              <p className="muted">{t("No data for the selected period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("User")}</th>
                      <th scope="col" className="end">{t("Total Hours")}</th>
                      <th scope="col" className="end">{t("Regular Hours")}</th>
                      <th scope="col" className="end">{t("Overtime Hours")}</th>
                      <th scope="col" className="end">{t("Undertime Hours")}</th>
                      <th scope="col" className="end">{t("Billable Hours")}</th>
                      <th scope="col" className="end">{t("Days with Overtime")}</th>
                      <th scope="col" className="end">{t("Days Under")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.rows.map((row) => (
                      <tr key={row.user_id ?? row.username}>
                        <td data-label={t("User")}><Data>{row.username}</Data></td>
                        <td data-label={t("Total Hours")} className="end"><Hours hours={row.hours} /></td>
                        <td data-label={t("Regular Hours")} className="end"><Hours hours={row.regular_hours} /></td>
                        <td data-label={t("Overtime Hours")} className="end"><Hours hours={row.overtime_hours} /></td>
                        <td data-label={t("Undertime Hours")} className="end"><Hours hours={row.undertime_hours} /></td>
                        <td data-label={t("Billable Hours")} className="end"><Hours hours={row.billable_hours} /></td>
                        <td data-label={t("Days with Overtime")} className="end"><Num value={row.days_with_overtime} /></td>
                        <td data-label={t("Days Under")} className="end"><Num value={row.days_under} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="user" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
