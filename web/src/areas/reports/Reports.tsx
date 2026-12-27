import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  addDays,
  api,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Form,
  Grid,
  Hours,
  LinkButton,
  Loading,
  Money,
  Num,
  PageHead,
  Row,
  Stack,
  StatTile,
  startOfWeek,
  t,
  today,
  useSettings,
  type Values,
} from "../../kit";
import { REPORTS_API } from "./parts.tsx";
import type { Comparison, Overview } from "./types/index.ts";

function ReportLinks() {
  return (
    <Grid min={12}>
      <LinkButton to="/reports/time" variant="primary">{t("Time Report")}</LinkButton>
      <LinkButton to="/reports/uninvoiced">{t("Uninvoiced Report")}</LinkButton>
      <LinkButton to="/reports/receivables">{t("Receivables Aging")}</LinkButton>
      <LinkButton to="/reports/profit">{t("Profit Report")}</LinkButton>
      <LinkButton to="/reports/project">{t("Project Report")}</LinkButton>
      <LinkButton to="/reports/user">{t("User Report")}</LinkButton>
      <LinkButton to="/reports/summary">{t("Summary Report")}</LinkButton>
      <LinkButton to="/reports/tasks">{t("Task Report")}</LinkButton>
      <LinkButton to="/reports/time-entries">{t("Time Entries Report")}</LinkButton>
      <LinkButton to="/reports/unpaid-hours">{t("Unpaid Hours Report")}</LinkButton>
      <LinkButton to="/reports/estimates-vs-actuals">{t("Estimates vs Actuals")}</LinkButton>
      <LinkButton to="/reports/week-in-review">{t("Week in Review")}</LinkButton>
      <LinkButton to="/reports/utilization">{t("Utilization Report")}</LinkButton>
      <LinkButton to="/analytics">{t("Analytics")}</LinkButton>
    </Grid>
  );
}

export default function ReportsPage() {
  const navigate = useNavigate();
  const settings = useSettings();
  const [period, setPeriod] = useState<"month" | "year">("month");
  const overview = useQuery({ queryKey: ["reports", "overview"], queryFn: () => api.get<Overview>(`${REPORTS_API}/overview`) });
  const comparison = useQuery({
    queryKey: ["reports", "comparison", period],
    queryFn: () => api.get<Comparison>(`${REPORTS_API}/comparison`, { period }),
  });
  const day = today(settings.timezone);
  const go = (start: string, end: string) => navigate(`/reports/time?start_date=${start}&end_date=${end}`);
  const apply = (values: Values) => {
    const start = String(values.start_date ?? "");
    const end = String(values.end_date ?? "");
    if (start || end) go(start || day, end || day);
  };
  const data = overview.data;
  const summary = data?.summary;
  return (
    <Stack gap="large">
      <PageHead title={t("Reports")} sub={t("View reports and analytics for your time tracking data")} />
      <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
      {overview.isPending && <Loading />}
      {data && summary && (
        <Grid min={10}>
          <StatTile label={t("Total Hours")} value={<Hours hours={summary.total_hours} />} hint={t("All time")} />
          <StatTile label={t("Billable Hours")} value={<Hours hours={summary.billable_hours} />} hint={t("All time")} />
          <StatTile label={t("Active Projects")} value={<Num value={summary.active_projects} />} hint={t("Currently active")} />
          <StatTile label={t("Active Users")} value={<Num value={summary.total_users} />} hint={t("Currently active")} />
          <StatTile label={t("Total Payments")} value={<Money value={summary.total_payments} />} hint={t("Last 30 days")} />
          <StatTile label={t("Payments Received")} value={<Num value={summary.payment_count} />} hint={t("Last 30 days")} />
          <StatTile label={t("Gateway Fees")} value={<Money value={summary.payment_fees} />} hint={t("Last 30 days")} />
        </Grid>
      )}
      <Card title={t("Report Types")}>
        <ReportLinks />
      </Card>
      <Card title={t("Date Range & Comparison")}>
        <Stack gap="large">
          <div>
            <h3>{t("Quick Date Ranges")}</h3>
            <Row>
              <Button onClick={() => go(day, day)}>{t("Today")}</Button>
              <Button onClick={() => go(startOfWeek(day, settings.week_start_day ?? 1), day)}>{t("This Week")}</Button>
              <Button onClick={() => go(`${day.slice(0, 7)}-01`, day)}>{t("This Month")}</Button>
              <Button onClick={() => go(`${day.slice(0, 4)}-01-01`, day)}>{t("This Year")}</Button>
            </Row>
          </div>
          <Form
            fields={[
              { name: "start_date", label: t("Start Date"), type: "date" },
              { name: "end_date", label: t("End Date"), type: "date" },
            ]}
            values={{ start_date: addDays(day, -30), end_date: day }}
            submitLabel={t("Apply")}
            onSubmit={apply}
            noGuard
          />
          <div>
            <h3>{t("Comparison View")}</h3>
            <Row>
              <Button aria-pressed={period === "month"} variant={period === "month" ? "primary" : "plain"} onClick={() => setPeriod("month")}>
                {t("This Month vs Last Month")}
              </Button>
              <Button aria-pressed={period === "year"} variant={period === "year" ? "primary" : "plain"} onClick={() => setPeriod("year")}>
                {t("This Year vs Last Year")}
              </Button>
            </Row>
            <ErrorBox error={comparison.error} retry={() => void comparison.refetch()} />
            {comparison.data && (
              <Grid min={10}>
                <StatTile label={t("Current period")} value={<Hours hours={comparison.data.current.hours} />} />
                <StatTile label={t("Previous period")} value={<Hours hours={comparison.data.previous.hours} />} />
                <StatTile label={t("Change")} value={<span data-fmt="">{comparison.data.change}%</span>} />
              </Grid>
            )}
          </div>
        </Stack>
      </Card>
      <Card
        title={t("Recent Entries")}
        actions={<LinkButton to="/timer/manual" variant="primary">{t("Log Time")}</LinkButton>}
      >
        {!data || data.recent_entries.length === 0 ? (
          <EmptyState title={t("No recent entries.")} text={t("Start tracking time to see entries here.")}>
            <LinkButton to="/timer/manual" variant="primary">{t("Log Time")}</LinkButton>
          </EmptyState>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Project")}</th>
                  <th scope="col" className="end">{t("Duration")}</th>
                  <th scope="col">{t("Date")}</th>
                </tr>
              </thead>
              <tbody>
                {data.recent_entries.map((entry) => (
                  <tr key={entry.id}>
                    <td data-label={t("Project")}>
                      {entry.project_name ? <Data>{entry.project_name}</Data> : <span className="muted">{t("No project")}</span>}
                    </td>
                    <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                    <td data-label={t("Date")}><DateText value={entry.work_date} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </Stack>
  );
}
