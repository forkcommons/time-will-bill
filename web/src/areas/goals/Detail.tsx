import { Card, DateText, EmptyState, ErrorBox, Facts, Grid, Hours, LinkButton, Loading, Num, PageHead, Progress, Row, Stack, StatTile, t, useLive } from "../../kit";
import { StatusBadge, statusTone } from "./parts.tsx";
import { useGoal } from "./useGoal.ts";

export default function GoalDetailPage() {
  const query = useGoal();
  useLive("weekly_goal.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const { weekly_goal: goal, daily, time_entries: entries } = query.data;
  const dayTarget = goal.target_hours / (goal.exclude_weekends ? 5 : 7);
  return (
    <Stack gap="large">
      <PageHead
        title={t("Weekly Goal Details")}
        back={{ to: "/goals", label: t("Weekly Goals") }}
        sub={<><DateText value={goal.week_start_date} /> – <DateText value={goal.week_end_date} />{goal.exclude_weekends && ` · ${t("5-day work week")}`}</>}
        actions={<LinkButton to={`/goals/${goal.id}/edit`} variant="primary">{t("Edit")}</LinkButton>}
      />
      <Grid min={11}>
        <StatTile label={t("Target Hours")} value={<Hours hours={goal.target_hours} />} />
        <StatTile label={t("Actual Hours")} value={<Hours hours={goal.actual_hours} />} />
        <StatTile tone={statusTone[goal.status]} label={t("Status")} value={<StatusBadge status={goal.status} />} />
      </Grid>
      <Card title={t("Progress")}>
        <Stack>
          <Row between>
            <span><Hours hours={goal.actual_hours} /> / <Hours hours={goal.target_hours} /></span>
            <strong data-fmt="">{goal.progress_percentage}%</strong>
          </Row>
          <Progress value={goal.progress_percentage} tone={statusTone[goal.status]} label={t("Progress")} />
          <Facts items={[
            [t("Remaining Hours"), <Hours hours={goal.remaining_hours} />],
            [t("Days Remaining"), <Num value={goal.days_remaining} />],
            [t("Avg Hours/Day Needed"), <Hours hours={goal.average_hours_per_day} />],
          ]} />
        </Stack>
      </Card>
      <Card title={t("Daily Breakdown")}>
        <table>
          <tbody>
            {daily.map((day) => (
              <tr key={day.date}>
                <th scope="row"><DateText value={day.date} weekday /></th>
                <td className="end"><Hours hours={day.hours} /></td>
                <td style={{ inlineSize: "40%", verticalAlign: "middle" }}>
                  <Progress value={dayTarget > 0 ? (day.hours / dayTarget) * 100 : 0} label={t("Progress")} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>
      {goal.notes && (
        <Card title={t("Notes")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{goal.notes}</p>
        </Card>
      )}
      <Card title={t("Time Entries This Week ({count})", { count: entries.length })}>
        {!entries.length && <EmptyState title={t("No time entries recorded for this week yet")} />}
        {entries.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Project")}</th>
                <th scope="col">{t("Start")}</th>
                <th scope="col">{t("Notes")}</th>
                <th scope="col" className="end">{t("Duration")}</th>
              </tr>
            </thead>
            <tbody>
              {entries.map((entry) => (
                <tr key={entry.id}>
                  <td data-label={t("Project")}>
                    <span data-raw="">{entry.project_name ?? entry.client_name}</span>
                    {!entry.project_name && entry.client_name && <span className="muted"> ({t("Direct")})</span>}
                    {!entry.project_name && !entry.client_name && t("No Project")}
                    {entry.task_name && <span className="muted" data-raw=""> · {entry.task_name}</span>}
                  </td>
                  <td data-label={t("Start")}><DateText value={entry.start_time} /></td>
                  <td data-label={t("Notes")} data-raw="">{entry.notes && (entry.notes.length > 50 ? `${entry.notes.slice(0, 50)}…` : entry.notes)}</td>
                  <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
    </Stack>
  );
}
