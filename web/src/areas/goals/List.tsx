import { useQuery } from "@tanstack/react-query";
import { api, Card, DataTable, DateText, ErrorBox, Facts, Grid, Hours, LinkButton, Num, PageHead, Progress, Row, Stack, StatTile, t, useLive, type Page } from "../../kit";
import { goalsApi, StatusBadge, statuses } from "./parts.tsx";
import type { Goal, GoalStats } from "./types/index.ts";

function Week({ goal }: { goal: Goal }) {
  return (
    <>
      <DateText value={goal.week_start_date} /> – <DateText value={goal.week_end_date} />
      {goal.exclude_weekends && <span className="muted"> ({t("Weekdays only")})</span>}
    </>
  );
}

function CurrentWeek({ goal }: { goal: Goal }) {
  return (
    <Card title={t("Current Week Goal")} actions={<><LinkButton to={`/goals/${goal.id}`} small>{t("View Details")}</LinkButton><LinkButton to={`/goals/${goal.id}/edit`} small>{t("Edit Goal")}</LinkButton></>}>
      <Stack>
        <p><Week goal={goal} /></p>
        <Row between>
          <span><Hours hours={goal.actual_hours} /> / <Hours hours={goal.target_hours} /></span>
          <strong data-fmt="">{goal.progress_percentage}%</strong>
        </Row>
        <Progress value={goal.progress_percentage} label={t("Progress")} />
        <Facts items={[
          [t("Remaining Hours"), <Hours hours={goal.remaining_hours} />],
          [t("Days Remaining"), <Num value={goal.days_remaining} />],
          [t("Avg Hours/Day Needed"), <Hours hours={goal.average_hours_per_day} />],
        ]} />
      </Stack>
    </Card>
  );
}

export default function GoalList() {
  const stats = useQuery({ queryKey: ["goals", "stats"], queryFn: () => api.get<GoalStats>(`${goalsApi}/stats`) });
  const current = useQuery({ queryKey: ["goals", "current"], queryFn: () => api.get<{ weekly_goal: Goal | null }>(`${goalsApi}/current`) });
  useLive("weekly_goal.", () => {
    void stats.refetch();
    void current.refetch();
  });
  return (
    <Stack gap="large">
      <PageHead title={t("Weekly Time Goals")} sub={t("Set and track your weekly hour targets")} actions={<LinkButton to="/goals/new" variant="primary">{t("New Goal")}</LinkButton>} />
      <ErrorBox error={stats.error ?? current.error} />
      {stats.data && (
        <Grid min={10}>
          <StatTile label={t("Total Goals")} value={<Num value={stats.data.total_goals} />} />
          <StatTile tone="good" label={t("Completed")} value={<Num value={stats.data.completed} />} />
          <StatTile tone="bad" label={t("Failed")} value={<Num value={stats.data.failed} />} />
          <StatTile tone="info" label={t("Success Rate")} value={<span data-fmt="">{stats.data.completion_rate}%</span>} />
        </Grid>
      )}
      {current.data?.weekly_goal && <CurrentWeek goal={current.data.weekly_goal} />}
      {current.data && !current.data.weekly_goal && (
        <Card title={t("No goal set for this week")}>
          <Stack>
            <p>{t("Create a weekly time goal to start tracking your progress")}</p>
            <div><LinkButton to="/goals/new" variant="primary">{t("Create Goal")}</LinkButton></div>
          </Stack>
        </Card>
      )}
      <Card title={t("Goal History")}>
        <DataTable<Goal>
          id="goals"
          load={(params) => api.get<Page<Goal>>(goalsApi, params)}
          search={false}
          filters={[{ name: "status", label: t("Status"), options: statuses() }]}
          rowLink={(goal) => `/goals/${goal.id}`}
          columns={[
            { id: "week_start_date", label: t("Week"), sort: true, render: (g) => <Week goal={g} /> },
            { id: "status", label: t("Status"), sort: true, render: (g) => <StatusBadge status={g.status} /> },
            { id: "target_hours", label: t("Target"), sort: true, end: true, render: (g) => <Hours hours={g.target_hours} /> },
            { id: "actual_hours", label: t("Actual"), end: true, render: (g) => <Hours hours={g.actual_hours} /> },
            { id: "progress_percentage", label: t("Progress"), end: true, render: (g) => <span data-fmt="">{g.progress_percentage}%</span> },
          ]}
          empty={{ title: t("No goals yet"), text: t("Create a weekly time goal to start tracking your progress"), action: <LinkButton to="/goals/new" variant="primary">{t("Create Goal")}</LinkButton> }}
        />
      </Card>
    </Stack>
  );
}
