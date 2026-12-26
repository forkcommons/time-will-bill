import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Badge, Card, DateText, ErrorBox, Facts, Grid, Hours, Loading, Money, Num, PageHead, Progress, Stack, StatTile, t, type Tone,
} from "../../kit";
import type { Health } from "./types/index.ts";

function statusTone(status: string): Tone {
  if (status === "red") return "bad";
  if (status === "amber") return "warn";
  return "good";
}

function statusLabel(status: string): string {
  if (status === "red") return t("At risk");
  if (status === "amber") return t("Watch");
  return t("Healthy");
}

export default function ProjectHealth() {
  const { id = "" } = useParams();
  const query = useQuery({
    queryKey: ["projects", "health", id],
    queryFn: () => api.get<{ health: Health }>(`/api/v1/projects/${encodeURIComponent(id)}/health`),
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const h = query.data.health;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Project Health")}
        back={{ to: `/projects/${id}`, label: t("Project") }}
        actions={<Badge tone={statusTone(h.status)}>{statusLabel(h.status)}</Badge>}
      />
      <Grid min={11}>
        <StatTile label={t("Budget Used")} tone={statusTone(h.status)} value={<span data-fmt="">{h.budget.burn_percent}%</span>} />
        <StatTile label={t("Consumed")} value={<Money value={h.budget.consumed} />} hint={<Money value={h.budget.amount} />} />
        <StatTile label={t("Tasks Done")} value={<Num value={h.tasks.done} />} hint={t("of {count}", { count: h.tasks.total })} />
        <StatTile label={t("Hours Tracked")} value={<Hours hours={h.hours.tracked} />} hint={h.hours.budget === null ? undefined : <Hours hours={h.hours.budget} />} />
      </Grid>
      <Card title={t("Budget")}>
        <Stack>
          <Progress value={h.budget.burn_percent} label={t("Budget used")} tone={statusTone(h.status)} />
          <Facts
            items={[
              [t("Budget Amount"), <Money value={h.budget.amount} />],
              [t("Consumed"), <Money value={h.budget.consumed} />],
              [t("Hours Tracked"), <Hours hours={h.hours.tracked} />],
              [t("Hours Remaining"), h.hours.remaining === null ? "—" : <Hours hours={h.hours.remaining} />],
            ]}
          />
        </Stack>
      </Card>
      <Card title={t("Tasks and Milestones")}>
        <Facts
          items={[
            [t("Tasks"), <Num value={h.tasks.total} />],
            [t("Overdue Tasks"), <Num value={h.tasks.overdue} />],
            [t("Task Completion"), <span data-fmt="">{h.tasks.completion_percent}%</span>],
            [t("Milestones"), <Num value={h.milestones.total} />],
            [t("Upcoming Milestones"), <Num value={h.milestones.upcoming} />],
            [t("Missed Milestones"), <Num value={h.milestones.missed} />],
            [t("Completed Milestones"), <Num value={h.milestones.completed} />],
          ]}
        />
        {h.overdue_tasks.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Overdue Task")}</th>
                <th scope="col">{t("Due")}</th>
              </tr>
            </thead>
            <tbody>
              {h.overdue_tasks.map((task) => (
                <tr key={task.id}>
                  <td data-label={t("Overdue Task")} data-raw="">{task.name}</td>
                  <td data-label={t("Due")}><DateText value={task.due_date} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Contributors This Month")}>
        {!h.contributors.length ? (
          <p className="muted">{t("No hours tracked this month yet.")}</p>
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Person")}</th>
                <th scope="col" className="end">{t("Hours")}</th>
              </tr>
            </thead>
            <tbody>
              {h.contributors.map((c) => (
                <tr key={c.id}>
                  <td data-label={t("Person")} data-raw="">{c.name}</td>
                  <td data-label={t("Hours")} className="end"><Hours hours={c.hours} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Weekly Spend")}>
        {!h.weekly_spend.length ? (
          <p className="muted">{t("No billable hours in the last 12 weeks.")}</p>
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Week")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
              </tr>
            </thead>
            <tbody>
              {h.weekly_spend.map((w) => (
                <tr key={w.week}>
                  <td data-label={t("Week")} data-raw="">{w.week}</td>
                  <td data-label={t("Amount")} className="end"><Money value={w.amount} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
    </Stack>
  );
}
