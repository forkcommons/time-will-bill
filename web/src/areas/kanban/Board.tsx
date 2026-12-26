import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import {
  api,
  Badge,
  Board as KitBoard,
  Button,
  Card,
  DateText,
  ErrorBox,
  LinkButton,
  Loading,
  Menu,
  PageHead,
  Progress,
  Row,
  Stack,
  t,
  useCan,
  useLive,
  useToast,
  type BoardColumn,
} from "../../kit";
import { BOARD_API } from "./parts.tsx";
import type { Board, BoardTask } from "./types/index.ts";

export default function KanbanBoard() {
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [projectIds, setProjectIds] = useState<number[]>([]);
  const [userIds, setUserIds] = useState<number[]>([]);
  const query = useQuery({
    queryKey: ["kanban", "board", projectIds.join(","), userIds.join(",")],
    queryFn: () =>
      api.get<Board>(BOARD_API, {
        project_ids: projectIds.length ? projectIds.join(",") : undefined,
        user_ids: userIds.length ? userIds.join(",") : undefined,
      }),
  });
  const refresh = () => client.invalidateQueries({ queryKey: ["kanban"] });
  useLive("kanban_columns_updated", () => void refresh());
  useLive("task.", () => void refresh());

  if (!query.data) {
    return query.error ? (
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
    ) : (
      <Loading />
    );
  }
  const board = query.data;
  const singleProject = projectIds.length === 1 ? projectIds[0] : null;

  const toggle = (list: number[], id: number, set: (next: number[]) => void) =>
    set(list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);

  const move = async (taskId: string, columnKey: string) => {
    const task = board.tasks.find((x) => x.id === Number(taskId));
    if (!task || task.status === columnKey) return;
    const column = board.columns.find((c) => c.key === columnKey);
    try {
      await api.post(`/api/v1/tasks/${task.id}/status`, { status: columnKey });
      await refresh();
      toast(t("Task moved to {column}", { column: column?.label ?? columnKey }));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
      await refresh();
    }
  };

  const startTimer = async (task: BoardTask) => {
    try {
      await api.post("/api/v1/timer/start", { project_id: task.project_id, task_id: task.id });
      await refresh();
      toast(t("Timer started"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const stopTimer = async () => {
    try {
      await api.post("/api/v1/timer/stop", {});
      await refresh();
      toast(t("Timer stopped"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const columns: BoardColumn<BoardTask>[] = board.columns.map((column) => {
    const items = board.tasks.filter((task) => task.status === column.key);
    const over = column.wip_limit !== null && items.length > column.wip_limit;
    const title =
      column.wip_limit !== null
        ? `${column.label} · ${t("WIP limit: {count}", { count: column.wip_limit })}${over ? ` ${t("(over limit)")}` : ""}`
        : column.label;
    return { id: column.key, title, items };
  });

  const renderTask = (task: BoardTask) => {
    const running = board.active_timer_task_id === task.id;
    const names = task.assignees.map((a) => a.display_name).join(", ");
    return (
      <Stack gap="small">
        <Row between>
          <Link to={`/tasks/${task.id}`}>
            <strong>{task.name}</strong>
          </Link>
          <Badge tone={task.priority === "urgent" || task.priority === "high" ? "bad" : "neutral"}>
            {task.priority_display}
          </Badge>
        </Row>
        <Row>
          <Badge tone="neutral">{task.project_code}</Badge>
          {running && <Badge tone="info">{t("Active")}</Badge>}
          {task.is_overdue && <Badge tone="bad">{t("Overdue")}</Badge>}
        </Row>
        {task.description && (
          <span className="muted" data-raw="">
            {task.description.length > 90 ? `${task.description.slice(0, 90)}…` : task.description}
          </span>
        )}
        {task.estimated_hours !== null && (
          <div>
            <Row between>
              <span className="muted">{t("Progress")}</span>
              <span data-fmt="">{task.progress_percentage}%</span>
            </Row>
            <Progress value={task.progress_percentage} label={t("Progress")} />
          </div>
        )}
        <Row between>
          <span className="muted">
            {names && <span data-raw="">{names}</span>}
            {task.checklist_total > 0 && (
              <span data-fmt="">
                {" "}
                ☑ {task.checklist_done}/{task.checklist_total}
              </span>
            )}
          </span>
          {task.due_date && <DateText value={task.due_date} />}
        </Row>
        <Row>
          {running ? (
            <Button small onClick={() => void stopTimer()}>
              {t("Stop Timer")}
            </Button>
          ) : (
            <Button small onClick={() => void startTimer(task)}>
              {t("Start Timer")}
            </Button>
          )}
          <LinkButton small to={`/tasks/${task.id}/edit`}>
            {t("Edit Task")}
          </LinkButton>
        </Row>
      </Stack>
    );
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Kanban Board")}
        sub={t("Drag tasks between columns to update their status")}
        actions={
          <>
            <LinkButton
              to={`/tasks/new?next=/kanban${singleProject ? `&project_id=${singleProject}` : ""}`}
            >
              {t("Add task")}
            </LinkButton>
            {can("manage_kanban") && (
              <LinkButton to="/kanban/columns" variant="primary">
                {t("Manage Columns")}
              </LinkButton>
            )}
          </>
        }
      />
      <Card>
        <Row>
          <Menu
            label={
              projectIds.length
                ? t("Project: {count} chosen", { count: projectIds.length })
                : t("Project: All Projects")
            }
            items={board.projects.map((p) => ({
              label: p.name,
              raw: true,
              checked: projectIds.includes(p.id),
              onSelect: () => toggle(projectIds, p.id, setProjectIds),
            }))}
          />
          <Menu
            label={
              userIds.length
                ? t("Assigned to: {count} chosen", { count: userIds.length })
                : t("Assigned to: All Users")
            }
            items={board.users.map((u) => ({
              label: u.display_name,
              raw: true,
              checked: userIds.includes(u.id),
              onSelect: () => toggle(userIds, u.id, setUserIds),
            }))}
          />
          {(projectIds.length > 0 || userIds.length > 0) && (
            <Button
              small
              onClick={() => {
                setProjectIds([]);
                setUserIds([]);
              }}
            >
              {t("Clear filters")}
            </Button>
          )}
        </Row>
      </Card>
      {columns.length === 0 && (
        <Card>
          <Stack>
            <p>{t("No columns on this board yet.")}</p>
            {can("manage_kanban") && (
              <div>
                <LinkButton to="/kanban/columns" variant="primary">
                  {t("Manage Columns")}
                </LinkButton>
              </div>
            )}
          </Stack>
        </Card>
      )}
      {columns.length > 0 && (
        <KitBoard<BoardTask>
          columns={columns}
          id={(task) => String(task.id)}
          name={(task) => task.name}
          render={renderTask}
          onMove={(taskId, column) => void move(taskId, column)}
        />
      )}
    </Stack>
  );
}
