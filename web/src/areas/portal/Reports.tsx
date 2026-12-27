import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api, Card, Data, DateText, ErrorBox, Grid, Hours, Loading, Money, Num, PageHead, Stack, StatTile, Tabs, formatMoney, t,
} from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { ReportData } from "./types/index.ts";

const DAYS = [7, 30, 90, 365] as const;

export default function PortalReports() {
  const [params, setParams] = useSearchParams();
  const requested = Number(params.get("days") ?? "30");
  const days = (DAYS as readonly number[]).includes(requested) ? requested : 30;
  const query = useQuery({
    queryKey: ["portal", "reports", days],
    queryFn: () => api.get<ReportData>(`${portalApi}/reports`, { days }),
  });
  const data = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Reports")}
        sub={t("Project and invoice summaries — last {days} days", { days })}
        back={{ to: "/client-portal", label: t("Dashboard") }}
        actions={<a className="btn" href={`${portalApi}/reports?days=${days}&format=csv`} download>{t("Download CSV")}</a>}
      />
      <Tabs
        label={t("Date range")}
        value={String(days)}
        onChange={(next) => setParams({ days: next }, { replace: true })}
        tabs={DAYS.map((d) => ({ id: String(d), label: t("Last {days} days", { days: d }) }))}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Total Hours")} value={<Hours hours={data.total_hours} />} hint={t("Hours tracked")} />
            <StatTile label={t("Total Invoiced")} value={<Money value={data.invoice_summary.total} currency={data.currency} />} />
            <StatTile tone="good" label={t("Paid")} value={<Money value={data.invoice_summary.paid_amount} currency={data.currency} />} />
            <StatTile tone="warn" label={t("Outstanding")} value={<Money value={data.invoice_summary.unpaid} currency={data.currency} />} />
          </Grid>
          {data.invoice_summary.overpaid_amount > 0 && (
            <p role="status">{t("Paid more than the bill: {amount}", { amount: formatMoney(data.invoice_summary.overpaid_amount, data.currency) })}</p>
          )}
          <Card title={t("Project progress")}>
            {data.project_hours.length === 0 ? (
              <p className="muted">{t("No project hours data available.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col">{t("Status")}</th>
                      <th scope="col" className="end">{t("Total Hours")}</th>
                      <th scope="col" className="end">{t("Billable Hours")}</th>
                      <th scope="col" className="end">{t("Est. / Budget")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.project_hours.map((row) => (
                      <tr key={row.project.id}>
                        <td data-label={t("Project")}><Data>{row.project.name}</Data></td>
                        <td data-label={t("Status")}><Data>{row.project.status}</Data></td>
                        <td data-label={t("Total Hours")} className="end"><Hours hours={row.hours} /></td>
                        <td data-label={t("Billable Hours")} className="end"><Hours hours={row.billable_hours} /></td>
                        <td data-label={t("Est. / Budget")} className="end">
                          {row.estimated_hours !== null || row.budget_amount !== null ? (
                            <span className="row">
                              {row.estimated_hours !== null && <Hours hours={row.estimated_hours} />}
                              {row.budget_amount !== null && <Money value={row.budget_amount} currency={data.currency} />}
                            </span>
                          ) : (
                            "—"
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Card title={t("Task summary")}>
            {data.task_summary.total === 0 ? (
              <p className="muted">{t("No tasks yet.")}</p>
            ) : (
              <Stack gap="small">
                <p>{t("Total tasks: {count}", { count: data.task_summary.total })}</p>
                <div className="row">
                  {Object.entries(data.task_summary.by_status).map(([status, count]) => (
                    <span key={status} className="row"><Data>{status}</Data><Num value={count} /></span>
                  ))}
                </div>
              </Stack>
            )}
          </Card>
          <Card title={t("Time by date (last {days} days)", { days })}>
            {data.time_by_date.length === 0 ? (
              <p className="muted">{t("No time entries found")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col" className="end">{t("Hours")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.time_by_date.map((row) => (
                      <tr key={row.date}>
                        <td data-label={t("Date")}><DateText value={row.date} /></td>
                        <td data-label={t("Hours")} className="end"><Hours hours={row.hours} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Card title={t("Recent Time Entries (Last 30 Days)")}>
            {data.recent_entries.length === 0 ? (
              <p className="muted">{t("No recent time entries.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col" className="end">{t("Duration")}</th>
                      <th scope="col">{t("User")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.recent_entries.slice(0, 20).map((entry) => (
                      <tr key={entry.id}>
                        <td data-label={t("Date")}><DateText value={entry.start_time} /></td>
                        <td data-label={t("Project")}><Data>{entry.project_name ?? "—"}</Data></td>
                        <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                        <td data-label={t("User")}><Data>{entry.user_name ?? "—"}</Data></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
