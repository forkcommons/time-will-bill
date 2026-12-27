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
import type { UninvoicedReport } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "client_id", "project_id"];

export default function UninvoicedPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "uninvoiced", query],
    queryFn: () => api.get<UninvoicedReport>(`${REPORTS_API}/uninvoiced`, params),
  });
  const o = options.data;
  const fields: Field[] = [
    ...dateFields(o),
    ...(o
      ? [
          { name: "client_id", label: t("Client"), type: "choice", options: choiceOptions(o.clients) } as Field,
          { name: "project_id", label: t("Project"), type: "choice", options: choiceOptions(o.projects) } as Field,
        ]
      : []),
  ];
  const data = report.data;
  const apply = (values: Values) => setFilters(values);
  return (
    <Stack gap="large">
      <PageHead title={t("Uninvoiced Report")} sub={t("All work that is not on a bill yet")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={apply} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Uninvoiced hours")} value={<Hours hours={data.total_hours} />} />
            <StatTile label={t("Uninvoiced amount")} value={<Money value={data.total_amount} currency={data.currency} />} />
            <StatTile label={t("Projects")} value={<Num value={data.projects.length} />} />
            <StatTile label={t("Entries")} value={<Num value={data.entries.length} />} />
          </Grid>
          {data.warning && (
            <div className="error-box" role="status"><Data>{data.warning}</Data></div>
          )}
          <Card title={t("Uninvoiced by project")} actions={<ExportLinks base={`${REPORTS_API}/uninvoiced`} query={query} />}>
            {data.projects.length === 0 ? (
              <p className="muted">{t("Nothing is waiting for a bill in this period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col" className="end">{t("Entries")}</th>
                      <th scope="col" className="end">{t("Hours")}</th>
                      <th scope="col" className="end">{t("Hourly Rate")}</th>
                      <th scope="col" className="end">{t("Amount")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.projects.map((p) => (
                      <tr key={`${p.project_id ?? "client"}-${p.client_id ?? "none"}`}>
                        <td data-label={t("Client")}>{p.client_name ? <Data>{p.client_name}</Data> : "—"}</td>
                        <td data-label={t("Project")}><Data>{p.project_name}</Data></td>
                        <td data-label={t("Entries")} className="end"><Num value={p.entry_count} /></td>
                        <td data-label={t("Hours")} className="end"><Hours hours={p.hours} /></td>
                        <td data-label={t("Hourly Rate")} className="end"><Money value={p.hourly_rate} currency={data.currency} /></td>
                        <td data-label={t("Amount")} className="end"><Money value={p.amount} currency={data.currency} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Card title={t("Uninvoiced entries")}>
            {data.entries.length === 0 ? (
              <p className="muted">{t("No unbilled entries in this period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col">{t("User")}</th>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col">{t("Task")}</th>
                      <th scope="col">{t("Notes")}</th>
                      <th scope="col" className="end">{t("Hours")}</th>
                      <th scope="col" className="end">{t("Rate")}</th>
                      <th scope="col" className="end">{t("Amount")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.entries.map((e) => (
                      <tr key={e.id}>
                        <td data-label={t("Date")}><DateText value={e.work_date} /></td>
                        <td data-label={t("User")}><Data>{e.user_name}</Data></td>
                        <td data-label={t("Client")}>{e.client_name ? <Data>{e.client_name}</Data> : "—"}</td>
                        <td data-label={t("Project")}><Data>{e.project_name}</Data></td>
                        <td data-label={t("Task")}>{e.task_name ? <Data>{e.task_name}</Data> : "—"}</td>
                        <td data-label={t("Notes")}>
                          {e.pending_approval && <Badge tone="warn">{t("Pending approval")}</Badge>}{" "}
                          {e.notes ? <Data>{e.notes}</Data> : "—"}
                        </td>
                        <td data-label={t("Hours")} className="end"><Hours hours={e.hours} /></td>
                        <td data-label={t("Rate")} className="end"><Money value={e.hourly_rate} currency={data.currency} /></td>
                        <td data-label={t("Amount")} className="end"><Money value={e.amount} currency={data.currency} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="uninvoiced" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
