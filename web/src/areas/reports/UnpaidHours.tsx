import { useQuery } from "@tanstack/react-query";
import {
  api,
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
import type { UnpaidReport } from "./types/index.ts";

const KEYS = ["start_date", "end_date", "client_id"];

export default function UnpaidHoursPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "unpaid-hours", query],
    queryFn: () => api.get<UnpaidReport>(`${REPORTS_API}/unpaid-hours`, params),
  });
  const o = options.data;
  const fields: Field[] = [
    ...dateFields(o),
    ...(o ? [{ name: "client_id", label: t("Client"), type: "choice", options: choiceOptions(o.clients) } as Field] : []),
  ];
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Unpaid Hours Report")} sub={t("Billable hours that no fully paid bill holds, by client")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={(v: Values) => setFilters(v)} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Unpaid hours")} value={<Hours hours={data.summary.total_unpaid_hours} />} />
            <StatTile label={t("Estimated Amount")} value={<Money value={data.summary.total_estimated_amount} />} />
            <StatTile label={t("Clients")} value={<Num value={data.summary.clients_count} />} />
          </Grid>
          <Card title={t("Unpaid Hours by Client")} actions={<ExportLinks base={`${REPORTS_API}/unpaid-hours`} query={query} />}>
            {data.client_data.length === 0 ? (
              <p className="muted">{t("No unpaid hours in this period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col" className="end">{t("Total Hours")}</th>
                      <th scope="col" className="end">{t("Estimated Amount")}</th>
                      <th scope="col">{t("Projects")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.client_data.map((client) => (
                      <tr key={client.client_id}>
                        <td data-label={t("Client")}><Data>{client.client_name}</Data></td>
                        <td data-label={t("Total Hours")} className="end"><Hours hours={client.total_hours} /></td>
                        <td data-label={t("Estimated Amount")} className="end"><Money value={client.estimated_amount} /></td>
                        <td data-label={t("Projects")}>
                          <Stack gap="small">
                            {client.projects.map((p) => (
                              <Row key={p.project_id ?? "none"}>
                                <Data>{p.project_name}</Data>
                                <Hours hours={p.hours} />
                                <Money value={p.amount} />
                              </Row>
                            ))}
                          </Stack>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Card title={t("Unpaid entries")}>
            {data.client_data.length === 0 ? (
              <p className="muted">{t("No unpaid hours in this period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col">{t("User")}</th>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col">{t("Task")}</th>
                      <th scope="col">{t("Notes")}</th>
                      <th scope="col" className="end">{t("Hours")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.client_data.flatMap((client) =>
                      client.entries.map((entry) => (
                        <tr key={entry.id}>
                          <td data-label={t("Date")}><DateText value={entry.work_date} /></td>
                          <td data-label={t("User")}><Data>{entry.user_name}</Data></td>
                          <td data-label={t("Project")}><Data>{entry.project_name}</Data></td>
                          <td data-label={t("Task")}>{entry.task_name ? <Data>{entry.task_name}</Data> : "—"}</td>
                          <td data-label={t("Notes")}>{entry.notes ? <Data>{entry.notes}</Data> : "—"}</td>
                          <td data-label={t("Hours")} className="end"><Hours hours={entry.hours} /></td>
                        </tr>
                      )),
                    )}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="unpaid-hours" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
