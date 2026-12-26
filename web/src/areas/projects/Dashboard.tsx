import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Card, DateText, ErrorBox, Facts, Grid, Hours, Loading, Money, Num, PageHead, Stack, StatTile, t,
} from "../../kit";
import type { Dashboard } from "./types/index.ts";

const periods = () => [
  { value: "all", label: t("All time") },
  { value: "week", label: t("Last 7 days") },
  { value: "month", label: t("Last 30 days") },
  { value: "3months", label: t("Last 90 days") },
  { value: "year", label: t("Last 365 days") },
];

export default function ProjectDashboard() {
  const { id = "" } = useParams();
  const [period, setPeriod] = useState("all");
  const query = useQuery({
    queryKey: ["projects", "dashboard", id, period],
    queryFn: () => api.get<Dashboard>(`/api/v1/projects/${encodeURIComponent(id)}/dashboard`, { period }),
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const d = query.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Project Dashboard")}
        sub={<span data-raw="">{d.project.name}</span>}
        back={{ to: `/projects/${id}`, label: t("Project") }}
        actions={
          <label className="filter">
            <span>{t("Period")}</span>
            <select value={period} onChange={(e) => setPeriod(e.target.value)}>
              {periods().map((p) => <option key={p.value} value={p.value}>{p.label}</option>)}
            </select>
          </label>
        }
      />
      <Grid min={11}>
        <StatTile label={t("Budget")} value={<Money value={d.budget_data.budget_amount} />} />
        <StatTile label={t("Consumed")} tone={d.budget_data.threshold_exceeded ? "bad" : "neutral"} value={<Money value={d.budget_data.consumed_amount} />} />
        <StatTile label={t("Remaining")} value={<Money value={d.budget_data.remaining_amount} />} />
        <StatTile label={t("Tasks Done")} value={<Num value={d.task_stats.completed} />} hint={t("of {count}", { count: d.task_stats.total })} />
      </Grid>
      <Card title={t("Budget vs Actual")}>
        <Facts
          items={[
            [t("Budget Used"), <span data-fmt="">{d.budget_data.percentage}%</span>],
            [t("Hours Used"), <span data-fmt="">{d.budget_data.hours_percentage}%</span>],
            [t("Estimated Hours"), <Hours hours={d.budget_data.estimated_hours} />],
            [t("Actual Hours"), <Hours hours={d.budget_data.actual_hours} />],
            [t("Remaining Hours"), <Hours hours={d.budget_data.remaining_hours} />],
            [t("Threshold Exceeded"), d.budget_data.threshold_exceeded ? t("Yes") : t("No")],
          ]}
        />
      </Card>
      <Card title={t("Tasks")}>
        <Facts
          items={[
            [t("Total Tasks"), <Num value={d.task_stats.total} />],
            [t("Done"), <Num value={d.task_stats.completed} />],
            [t("In Progress"), <Num value={d.task_stats.in_progress} />],
            [t("To Do"), <Num value={d.task_stats.todo} />],
            [t("Overdue"), <Num value={d.task_stats.overdue} />],
            [t("Completion"), <span data-fmt="">{d.task_stats.completion_rate}%</span>],
          ]}
        />
      </Card>
      <Card title={t("Team Contributions")}>
        {!d.team_contributions.length ? (
          <p className="muted">{t("No time entries in this period.")}</p>
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Person")}</th>
                <th scope="col" className="end">{t("Hours")}</th>
                <th scope="col" className="end">{t("Entries")}</th>
                <th scope="col" className="end">{t("Tasks")}</th>
                <th scope="col" className="end">{t("Share")}</th>
              </tr>
            </thead>
            <tbody>
              {d.team_contributions.map((c) => (
                <tr key={c.user_id}>
                  <td data-label={t("Person")} data-raw="">{c.username}</td>
                  <td data-label={t("Hours")} className="end"><Hours hours={c.total_hours} /></td>
                  <td data-label={t("Entries")} className="end"><Num value={c.entry_count} /></td>
                  <td data-label={t("Tasks")} className="end"><Num value={c.task_count} /></td>
                  <td data-label={t("Share")} className="end"><span data-fmt="">{c.percentage}%</span></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Time Tracked")}>
        {!d.timeline_data.length ? (
          <p className="muted">{t("Choose a period to see the days worked.")}</p>
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Date")}</th>
                <th scope="col" className="end">{t("Hours")}</th>
              </tr>
            </thead>
            <tbody>
              {d.timeline_data.map((day) => (
                <tr key={day.date}>
                  <td data-label={t("Date")}><DateText value={day.date} /></td>
                  <td data-label={t("Hours")} className="end"><Hours hours={day.hours} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Costs")}>
        <Facts
          items={[
            [t("Total Costs"), <Money value={d.cost_data.total_costs} />],
            [t("Billable Costs"), <Money value={d.cost_data.billable_costs} />],
          ]}
        />
        {d.cost_data.by_category.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Category")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
                <th scope="col" className="end">{t("Count")}</th>
              </tr>
            </thead>
            <tbody>
              {d.cost_data.by_category.map((c) => (
                <tr key={c.category}>
                  <td data-label={t("Category")} data-raw="">{c.category}</td>
                  <td data-label={t("Amount")} className="end"><Money value={c.total_amount} /></td>
                  <td data-label={t("Count")} className="end"><Num value={c.count} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Recent Activity")}>
        {!d.recent_activities.length ? (
          <p className="muted">{t("No activity yet.")}</p>
        ) : (
          <Stack>
            {d.recent_activities.map((a) => (
              <div key={a.id}>
                <p data-raw="">{a.description ?? a.action}</p>
                <p className="muted"><span data-raw="">{a.user_name ?? ""}</span> · <DateText value={a.created_at} /></p>
              </div>
            ))}
          </Stack>
        )}
      </Card>
    </Stack>
  );
}
