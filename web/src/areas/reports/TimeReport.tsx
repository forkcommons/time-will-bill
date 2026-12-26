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
import type { TimeReport } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "client_id", "project_id", "task_id", "user_id", "group_by"];

export default function TimeReportPage() {
  const options = useOptions();
  const { params, setFilters } = useAddressFilters(KEYS);
  const group = params.group_by || "project";
  const query2 = new URLSearchParams(params);
  if (!query2.get("group_by")) query2.set("group_by", "project");
  const report = useQuery({
    queryKey: ["reports", "time", query2.toString()],
    queryFn: () => api.get<TimeReport>(`${REPORTS_API}/time`, Object.fromEntries(query2)),
  });
  const o = options.data;
  const fields: Field[] = [
    ...dateFields(o),
    {
      name: "group_by",
      label: t("Group by"),
      type: "choice",
      options: [
        { value: "project", label: t("Project") },
        { value: "client", label: t("Client") },
        { value: "task", label: t("Task") },
        { value: "person", label: t("Person") },
      ],
    },
    ...(o
      ? [
          { name: "client_id", label: t("Client"), type: "choice", options: choiceOptions(o.clients) } as Field,
          { name: "project_id", label: t("Project"), type: "choice", options: choiceOptions(o.projects) } as Field,
          { name: "task_id", label: t("Task"), type: "choice", options: choiceOptions(o.tasks) } as Field,
          ...(o.can_view_all
            ? [{ name: "user_id", label: t("User"), type: "choice", options: choiceOptions(o.users) } as Field]
            : []),
        ]
      : []),
  ];
  const apply = (values: Values) => setFilters(values);
  const data = report.data;
  const groupLabel =
    group === "client" ? t("Client") : group === "task" ? t("Task") : group === "person" ? t("Person") : t("Project");
  return (
    <Stack gap="large">
      <PageHead title={t("Time Report")} sub={t("Hours and billable amounts by client, project, task and person")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} defaults={{ group_by: "project" }} onApply={apply} />
      <ErrorBox error={report.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Total hours")} value={<Hours hours={data.total_hours} />} />
            <StatTile label={t("Billable hours")} value={<Hours hours={data.billable_hours} />} />
            <StatTile label={t("Entries")} value={<Num value={data.entry_count} />} />
          </Grid>
          <Card
            title={t("Time Report")}
            actions={<ExportLinks base={`${REPORTS_API}/time`} query={query2.toString()} />}
          >
            {data.rows.length === 0 ? (
              <p className="muted">{t("No time entries in this period. Choose another period or log time first.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{groupLabel}</th>
                      <th scope="col">{t("Currency")}</th>
                      <th scope="col" className="end">{t("Total hours")}</th>
                      <th scope="col" className="end">{t("Billable hours")}</th>
                      <th scope="col" className="end">{t("Non-billable hours")}</th>
                      <th scope="col" className="end">{t("Billable amount")}</th>
                      <th scope="col" className="end">{t("Entries")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.rows.map((row) => (
                      <tr key={`${row.key ?? "none"}-${row.name}-${row.currency}`}>
                        <td data-label={groupLabel}><Data>{row.name}</Data></td>
                        <td data-label={t("Currency")}><Data>{row.currency}</Data></td>
                        <td data-label={t("Total hours")} className="end"><Hours hours={row.total_hours} /></td>
                        <td data-label={t("Billable hours")} className="end"><Hours hours={row.billable_hours} /></td>
                        <td data-label={t("Non-billable hours")} className="end"><Hours hours={row.non_billable_hours} /></td>
                        <td data-label={t("Billable amount")} className="end"><Money value={row.billable_amount} currency={row.currency} /></td>
                        <td data-label={t("Entries")} className="end"><Num value={row.entry_count} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            {data.totals.length > 0 && (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Totals")}</th>
                      <th scope="col" className="end">{t("Total hours")}</th>
                      <th scope="col" className="end">{t("Billable hours")}</th>
                      <th scope="col" className="end">{t("Billable amount")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.totals.map((total) => (
                      <tr key={total.currency}>
                        <td data-label={t("Currency")}><Data>{total.currency}</Data></td>
                        <td data-label={t("Total hours")} className="end"><Hours hours={total.total_hours} /></td>
                        <td data-label={t("Billable hours")} className="end"><Hours hours={total.billable_hours} /></td>
                        <td data-label={t("Billable amount")} className="end"><Money value={total.billable_amount} currency={total.currency} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="time" params={params} onApply={(filters) => setFilters(filters)} />
        </>
      )}
    </Stack>
  );
}
