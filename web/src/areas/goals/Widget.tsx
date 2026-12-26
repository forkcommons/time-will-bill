import { useQuery } from "@tanstack/react-query";
import { api } from "../../kit/api.ts";
import { useLive } from "../../kit/live.ts";
import { t } from "../../kit/t.ts";
import { Card, ErrorBox, Facts, Hours, LinkButton, Loading, Num, Progress, Row, Stack } from "../../kit/ui.tsx";
import type { Goal } from "./types/index.ts";

export default function WeeklyGoalWidget() {
  const current = useQuery({ queryKey: ["goals", "current"], queryFn: () => api.get<{ weekly_goal: Goal | null }>("/api/v1/weekly-goals/current") });
  useLive("weekly_goal.", () => void current.refetch());
  const goal = current.data?.weekly_goal;
  return (
    <Card title={t("Weekly Goal")}>
      <Stack gap="small">
      <ErrorBox error={current.error} retry={() => void current.refetch()} />
      {current.isPending && <Loading />}
      {goal && (
        <>
          <Row between>
            <span><Hours hours={goal.actual_hours} /> / <Hours hours={goal.target_hours} /></span>
            <strong data-fmt="">{goal.progress_percentage}%</strong>
          </Row>
          <Progress value={goal.progress_percentage} label={t("Progress")} />
          <Facts items={[[t("Remaining"), <Hours hours={goal.remaining_hours} />], [t("Days Left"), <Num value={goal.days_remaining} />]]} />
          {goal.days_remaining > 0 && goal.remaining_hours > 0 && (
            <p className="muted">{t("Need {hours} h/day to reach goal", { hours: goal.average_hours_per_day })}</p>
          )}
          <LinkButton to="/goals" small>{t("View weekly goals")}</LinkButton>
        </>
      )}
      {current.data && !goal && (
        <>
          <p className="muted">{t("Set a weekly time goal to track your progress")}</p>
          <LinkButton to="/goals/new" variant="primary" small>{t("Create Goal")}</LinkButton>
        </>
      )}
      </Stack>
    </Card>
  );
}
