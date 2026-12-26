import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ErrorBox,
  Form,
  Grid,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import {
  adminApi,
  badgeTypeLabel,
  leaderboardTypeLabel,
  periodLabel,
  rarityLabel,
} from "./parts.tsx";
import type { AdminReply, Badge as BadgeRow, Leaderboard } from "./types/index.ts";

const actionMessage = (message: string | null | undefined, fallback: string): string => {
  if (message === "Badge created") return t("Badge created");
  if (message === "Badge activated") return t("Badge activated");
  if (message === "Badge deactivated") return t("Badge deactivated");
  if (message === "Leaderboard created") return t("Leaderboard created");
  if (message === "Leaderboard activated") return t("Leaderboard activated");
  if (message === "Leaderboard deactivated") return t("Leaderboard deactivated");
  return fallback;
};

export default function GamificationAdmin() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["leaderboard", "admin"],
    queryFn: () => api.get<AdminReply>(adminApi),
  });
  const [badgeKey, setBadgeKey] = useState(0);
  const [boardKey, setBoardKey] = useState(0);
  const refresh = () => client.invalidateQueries({ queryKey: ["leaderboard"] });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return null;
  const { badges, boards } = query.data;

  const toggleBadge = async (badge: BadgeRow) => {
    const reply = await api.post<{ message: string | null }>(adminApi, {
      action: "toggle_badge",
      badge_id: badge.id,
    });
    await refresh();
    toast(actionMessage(reply.message, t("Done")));
  };
  const toggleBoard = async (board: Leaderboard) => {
    const reply = await api.post<{ message: string | null }>(adminApi, {
      action: "toggle_leaderboard",
      board_id: board.id,
    });
    await refresh();
    toast(actionMessage(reply.message, t("Done")));
  };
  const badgeFields: Field[] = [
    { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
    { name: "description", label: t("Description"), type: "text" },
    { name: "icon", label: t("Icon"), type: "text", help: t("Icon class, like fa-medal") },
    { name: "points", label: t("Points"), type: "number" },
    {
      name: "badge_type",
      label: t("Badge type"),
      type: "choice",
      options: [
        { value: "achievement", label: t("Achievement") },
        { value: "milestone", label: t("Milestone") },
        { value: "streak", label: t("Streak") },
        { value: "special", label: t("Special") },
      ],
    },
    {
      name: "rarity",
      label: t("Rarity"),
      type: "choice",
      options: [
        { value: "common", label: t("Common") },
        { value: "rare", label: t("Rare") },
        { value: "epic", label: t("Epic") },
        { value: "legendary", label: t("Legendary") },
      ],
    },
    {
      name: "criteria_type",
      label: t("Criteria"),
      type: "choice",
      options: [
        { value: "time_tracked", label: t("Time tracked") },
        { value: "tasks_completed", label: t("Tasks completed") },
        { value: "projects_completed", label: t("Projects completed") },
        { value: "streak", label: t("Streak") },
        { value: "milestone", label: t("Milestone") },
      ],
    },
    {
      name: "target",
      label: t("Target"),
      type: "number",
      showIf: (v: Values) => v.criteria_type !== "milestone",
      help: t("Hours, tasks, projects or days, as the criteria says."),
    },
    {
      name: "milestone_type",
      label: t("Milestone"),
      type: "choice",
      showIf: (v: Values) => v.criteria_type === "milestone",
      options: [
        { value: "first_time_entry", label: t("First time entry") },
        { value: "first_task", label: t("First task") },
        { value: "first_project", label: t("First project") },
        { value: "first_invoice", label: t("First invoice") },
      ],
    },
  ];
  const boardFields: Field[] = [
    { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
    { name: "description", label: t("Description"), type: "text" },
    {
      name: "leaderboard_type",
      label: t("Leaderboard type"),
      type: "choice",
      options: [
        { value: "time_tracked", label: t("Time tracked") },
        { value: "tasks_completed", label: t("Tasks completed") },
        { value: "points", label: t("Points") },
        { value: "streak", label: t("Streak") },
        { value: "projects_completed", label: t("Projects completed") },
      ],
    },
    {
      name: "period",
      label: t("Period"),
      type: "choice",
      options: [
        { value: "weekly", label: t("Weekly") },
        { value: "monthly", label: t("Monthly") },
        { value: "daily", label: t("Daily") },
        { value: "all_time", label: t("All time") },
      ],
    },
  ];
  const createBadge = async (values: Values) => {
    const reply = await api.post<{ message: string | null }>(adminApi, {
      action: "badge",
      name: values.name,
      description: values.description,
      icon: values.icon,
      points: values.points,
      badge_type: values.badge_type,
      rarity: values.rarity,
      criteria_type: values.criteria_type,
      target: values.target,
      milestone_type: values.milestone_type,
    });
    await refresh();
    setBadgeKey((n) => n + 1);
    toast(actionMessage(reply.message, t("Badge created")));
  };
  const createBoard = async (values: Values) => {
    const reply = await api.post<{ message: string | null }>(adminApi, {
      action: "leaderboard",
      name: values.name,
      description: values.description,
      leaderboard_type: values.leaderboard_type,
      period: values.period,
    });
    await refresh();
    setBoardKey((n) => n + 1);
    toast(actionMessage(reply.message, t("Leaderboard created")));
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Leaderboard Admin")}
        sub={t("Manage badges and leaderboards")}
        back={{ to: "/leaderboard", label: t("Leaderboard") }}
      />
      <Grid min={20}>
        <Card title={t("Badges")}>
          <Stack>
            {badges.length === 0 ? (
              <p className="muted">{t("No badges yet.")}</p>
            ) : (
              <ul>
                {badges.map((badge) => (
                  <li key={badge.id}>
                    <Row between>
                      <div>
                        <Row>
                          <strong>{badge.name}</strong>
                          {!badge.is_active && <Badge>{t("inactive")}</Badge>}
                        </Row>
                        <p className="muted">
                          {t("{points} pts · {rarity} · {type}", {
                            points: badge.points,
                            rarity: rarityLabel(badge.rarity),
                            type: badgeTypeLabel(badge.badge_type),
                          })}
                        </p>
                      </div>
                      <Button small onClick={() => void toggleBadge(badge)}>
                        {badge.is_active ? t("Deactivate") : t("Activate")}
                      </Button>
                    </Row>
                  </li>
                ))}
              </ul>
            )}
            <Form
              key={badgeKey}
              fields={badgeFields}
              values={{
                icon: "fa-medal",
                points: "10",
                badge_type: "achievement",
                rarity: "common",
                criteria_type: "time_tracked",
                target: "10",
                milestone_type: "first_time_entry",
              }}
              submitLabel={t("Add badge")}
              noGuard
              onSubmit={createBadge}
            />
          </Stack>
        </Card>
        <Card title={t("Leaderboards")}>
          <Stack>
            {boards.length === 0 ? (
              <p className="muted">{t("No leaderboards yet.")}</p>
            ) : (
              <ul>
                {boards.map((board) => (
                  <li key={board.id}>
                    <Row between>
                      <div>
                        <Row>
                          <strong>{board.name}</strong>
                          {!board.is_active && <Badge>{t("inactive")}</Badge>}
                        </Row>
                        <p className="muted">
                          {t("{type} · {period}", {
                            type: leaderboardTypeLabel(board.leaderboard_type),
                            period: periodLabel(board.period),
                          })}
                        </p>
                      </div>
                      <Button small onClick={() => void toggleBoard(board)}>
                        {board.is_active ? t("Deactivate") : t("Activate")}
                      </Button>
                    </Row>
                  </li>
                ))}
              </ul>
            )}
            <Form
              key={boardKey}
              fields={boardFields}
              values={{ leaderboard_type: "time_tracked", period: "weekly" }}
              submitLabel={t("Add leaderboard")}
              noGuard
              onSubmit={createBoard}
            />
          </Stack>
        </Card>
      </Grid>
    </Stack>
  );
}
