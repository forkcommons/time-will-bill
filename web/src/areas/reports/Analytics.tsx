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
  Money,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  useMe,
  type Values,
} from "../../kit";
import { FilterCard, useAddressFilters } from "./parts.tsx";
import type {
  ChartData,
  EfficiencyData,
  InsightsReply,
  ProductivityStats,
  RevenueMetrics,
  SummaryWithComparison,
  TaskCompletion,
  TodayByTask,
} from "./types/index.ts";

const ANALYTICS_API = "/api/v1/analytics";

function ChartCard({ title, data, kind = "bar" }: { title: string; data?: ChartData; kind?: "bar" | "line" }) {
  if (!data) return null;
  // A figure this person may not see comes as null.
  if (data.datasets.some((d) => !d.data)) return null;
  const series = data.datasets.map((d) => ({ name: d.label, values: d.data.map(Number) }));
  return (
    <Card title={title}>
      {kind === "line" ? (
        <LineChart label={title} categories={data.labels} series={series} />
      ) : (
        <BarChart label={title} categories={data.labels} series={series} />
      )}
    </Card>
  );
}

export default function AnalyticsPage() {
  const me = useMe();
  const { params, setFilters } = useAddressFilters(["days"]);
  const days = params.days || "30";
  const q = { days };
  const summary = useQuery({ queryKey: ["reports", "analytics", "summary", days], queryFn: () => api.get<SummaryWithComparison>(`${ANALYTICS_API}/summary-with-comparison`, q) });
  const byDay = useQuery({ queryKey: ["reports", "analytics", "day", days], queryFn: () => api.get<ChartData>(`${ANALYTICS_API}/hours-by-day`, q) });
  const byHour = useQuery({ queryKey: ["reports", "analytics", "hour", days], queryFn: () => api.get<ChartData>(`${ANALYTICS_API}/hours-by-hour`, q) });
  const byProject = useQuery({ queryKey: ["reports", "analytics", "project", days], queryFn: () => api.get<ChartData>(`${ANALYTICS_API}/hours-by-project`, q) });
  const billable = useQuery({ queryKey: ["reports", "analytics", "billable", days], queryFn: () => api.get<ChartData>(`${ANALYTICS_API}/billable-vs-nonbillable`, q) });
  const trends = useQuery({ queryKey: ["reports", "analytics", "trends"], queryFn: () => api.get<ChartData>(`${ANALYTICS_API}/weekly-trends`, { weeks: "12" }) });
  const efficiency = useQuery({ queryKey: ["reports", "analytics", "efficiency", days], queryFn: () => api.get<EfficiencyData>(`${ANALYTICS_API}/project-efficiency`, q) });
  const revenue = useQuery({ queryKey: ["reports", "analytics", "revenue", days], queryFn: () => api.get<RevenueMetrics>(`${ANALYTICS_API}/revenue-metrics`, q) });
  const tasks = useQuery({ queryKey: ["reports", "analytics", "tasks", days], queryFn: () => api.get<TaskCompletion>(`${ANALYTICS_API}/task-completion`, q) });
  const insights = useQuery({ queryKey: ["reports", "analytics", "insights", days], queryFn: () => api.get<InsightsReply>(`${ANALYTICS_API}/insights`, q) });
  const today = useQuery({ queryKey: ["reports", "analytics", "today", days], queryFn: () => api.get<TodayByTask>(`${ANALYTICS_API}/today-by-task`, q) });
  const productivity = useQuery({ queryKey: ["reports", "analytics", "productivity", days], queryFn: () => api.get<ProductivityStats>(`/api/v1/productivity/stats`, { period: days }) });
  const error = summary.error ?? byDay.error ?? byHour.error ?? byProject.error ?? billable.error ?? trends.error ?? efficiency.error ?? revenue.error ?? tasks.error ?? insights.error ?? today.error ?? productivity.error;
  const pending = summary.isPending || byDay.isPending || byHour.isPending || byProject.isPending || billable.isPending || trends.isPending || efficiency.isPending || revenue.isPending || tasks.isPending || insights.isPending || today.isPending || productivity.isPending;
  const s = summary.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Analytics")} sub={t("Charts, insights and trends for your time tracking data")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard
        title={t("Period")}
        fields={[
          {
            name: "days",
            label: t("Period"),
            type: "choice",
            options: [
              { value: "7", label: t("Last 7 days") },
              { value: "30", label: t("Last 30 days") },
              { value: "90", label: t("Last 90 days") },
            ],
          },
        ]}
        params={params}
        defaults={{ days: "30" }}
        onApply={(v: Values) => setFilters(v)}
      />
      <ErrorBox error={error} />
      {pending && <Loading />}
      {s && (
        <Grid min={10}>
          <StatTile label={t("Total hours")} value={<Hours hours={s.total_hours} />} hint={<span data-fmt="">{s.total_hours_change}%</span>} />
          <StatTile label={t("Billable hours")} value={<Hours hours={s.billable_hours} />} hint={<span data-fmt="">{s.billable_hours_change}%</span>} />
          <StatTile label={t("Entries")} value={<Num value={s.total_entries} />} hint={<span data-fmt="">{s.entries_change}%</span>} />
          <StatTile label={t("Active projects")} value={<Num value={s.active_projects} />} />
          <StatTile label={t("Average hours a day")} value={<Hours hours={s.avg_daily_hours} />} />
          <StatTile label={t("Billable share")} value={<span data-fmt="">{s.billable_percentage}%</span>} />
          <StatTile label={t("Payments received")} value={<Money value={s.total_payments} />} hint={<Num value={s.payment_count} />} />
        </Grid>
      )}
      <ChartCard title={t("Hours by day")} data={byDay.data} kind="line" />
      <ChartCard title={t("Hours by hour of day")} data={byHour.data} />
      <ChartCard title={t("Hours by project")} data={byProject.data} />
      <ChartCard title={t("Billable vs non-billable")} data={billable.data} />
      <ChartCard title={t("Weekly trends")} data={trends.data} kind="line" />
      {efficiency.data && efficiency.data.datasets.every((d) => d.data) && (
        <Card title={t("Project efficiency")}>
          <BarChart
            label={t("Project efficiency")}
            categories={efficiency.data.labels}
            series={efficiency.data.datasets.map((d) => ({ name: d.label === "Hours" ? t("Hours") : t("Revenue"), values: d.data.map((v) => v ?? 0) }))}
          />
        </Card>
      )}
      {revenue.data && revenue.data.project_revenue && (
        <Card title={t("Revenue metrics")}>
          <Grid min={10}>
            <StatTile label={t("Total revenue")} value={<Money value={revenue.data.total_revenue} currency={revenue.data.currency} />} />
            <StatTile label={t("Billable hours")} value={<Hours hours={revenue.data.billable_hours} />} />
            <StatTile label={t("Average hourly rate")} value={<Money value={revenue.data.avg_hourly_rate} currency={revenue.data.currency} />} />
          </Grid>
          <BarChart
            label={t("Revenue by project")}
            categories={revenue.data.project_labels}
            series={[{ name: t("Revenue"), values: revenue.data.project_revenue.map(Number) }]}
          />
        </Card>
      )}
      {tasks.data && (
        <Card title={t("Task completion")}>
          <Grid min={10}>
            <StatTile label={t("Completed tasks")} value={<Num value={tasks.data.completed_count} />} />
            <StatTile label={t("To do")} value={<Num value={tasks.data.status_breakdown.todo} />} />
            <StatTile label={t("In progress")} value={<Num value={tasks.data.status_breakdown.in_progress} />} />
            <StatTile label={t("In review")} value={<Num value={tasks.data.status_breakdown.review} />} />
            <StatTile label={t("Done")} value={<Num value={tasks.data.status_breakdown.done} />} />
            <StatTile label={t("Cancelled")} value={<Num value={tasks.data.status_breakdown.cancelled} />} />
          </Grid>
          {tasks.data.project_labels.length > 0 && (
            <BarChart
              label={t("Task completion by project")}
              categories={tasks.data.project_labels}
              series={[{ name: t("Completion %"), values: tasks.data.project_completion_rates.map(Number) }]}
              format={(value) => `${value}%`}
            />
          )}
        </Card>
      )}
      {today.data && (
        <Card title={t("Today by task")}>
          {today.data.rows.length === 0 ? (
            <p className="muted">{t("No time entries on this day.")}</p>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Task")}</th>
                    <th scope="col" className="end">{t("Hours")}</th>
                  </tr>
                </thead>
                <tbody>
                  {today.data.rows.map((row) => (
                    <tr key={`${row.project_id ?? "none"}-${row.task_id ?? "none"}`}>
                      <td data-label={t("Task")}><Data>{row.label}</Data></td>
                      <td data-label={t("Hours")} className="end"><Hours hours={row.total_hours} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}
      {insights.data && insights.data.insights.length > 0 && (
        <Card title={t("Insights")}>
          <Stack>
            {insights.data.insights.map((insight, index) => (
              <div key={index}>
                <strong><Data>{insight.title}</Data></strong>
                <p><Data>{insight.message}</Data></p>
              </div>
            ))}
          </Stack>
        </Card>
      )}
      {productivity.data && (
        <Card title={t("Productivity")}>
          <Grid min={10}>
            <StatTile label={t("Today")} value={<Hours hours={productivity.data.summary.today_hours} />} />
            <StatTile label={t("This week")} value={<Hours hours={productivity.data.summary.week_hours} />} />
            <StatTile label={t("Weekly goal")} value={<span data-fmt="">{productivity.data.summary.week_goal_percent}%</span>} />
            <StatTile label={t("Billable share this week")} value={<span data-fmt="">{productivity.data.summary.billable_percent_week}%</span>} />
            <StatTile label={t("Days in a row")} value={<Num value={productivity.data.streak.current_streak} />} />
          </Grid>
          {productivity.data.summary.top_project_week && (
            <p>
              {t("Top project this week")}: <Data>{productivity.data.summary.top_project_week.name}</Data>{" "}
              <Hours hours={productivity.data.summary.top_project_week.hours} />
            </p>
          )}
          {productivity.data.insights.length > 0 && (
            <ul>
              {productivity.data.insights.map((text, index) => (
                <li key={index}><Data>{text}</Data></li>
              ))}
            </ul>
          )}
        </Card>
      )}
      {me.user.is_admin && <AdminAnalytics days={days} />}
    </Stack>
  );
}

function AdminAnalytics({ days }: { days: string }) {
  const q = { days };
  const byUser = useQuery({ queryKey: ["reports", "analytics", "user", days], queryFn: () => api.get<ChartData>(`${ANALYTICS_API}/hours-by-user`, q) });
  return (
    <>
      <ErrorBox error={byUser.error} />
      <ChartCard title={t("Hours by user")} data={byUser.data} />
    </>
  );
}
