import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, Data, DateText, Dialog, EmptyState, ErrorBox, Form, Grid, Hours, LinkButton, Loading, PageHead, Progress, Stack, t, tn, useToast, type Values } from "../../kit";
import type { Task } from "../tasks/types/index.ts";

const PRIORITIES = [
  { value: "low", label: t("Low") },
  { value: "medium", label: t("Medium") },
  { value: "high", label: t("High") },
  { value: "urgent", label: t("Urgent") },
];

export default function OverdueTasks() {
  const client = useQueryClient();
  const toast = useToast();
  const [bulk, setBulk] = useState<"due" | "priority" | null>(null);
  const query = useQuery({
    queryKey: ["tasks", "overdue"],
    queryFn: () => api.get<{ tasks: Task[]; total: number }>("/api/v1/tasks", { overdue: "1", per_page: 100 }),
  });
  const tasks = query.data?.tasks ?? [];
  const ids = tasks.map((task) => task.id);
  const refresh = () => client.invalidateQueries({ queryKey: ["tasks"] });

  const startTimer = async (task: Task) => {
    try {
      await api.post("/api/v1/timer/start", { project_id: task.project_id, task_id: task.id });
      toast(t("Timer started"));
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Could not start the timer"), { tone: "bad" });
    }
  };
  const extend = async (values: Values) => {
    const reply = await api.post<{ message: string }>("/api/v1/tasks/bulk-due-date", { task_ids: ids, due_date: values.due_date });
    await refresh();
    setBulk(null);
    toast(reply.message);
  };
  const priorities = async (values: Values) => {
    const reply = await api.post<{ message: string }>("/api/v1/tasks/bulk-priority", { task_ids: ids, priority: values.priority });
    await refresh();
    setBulk(null);
    toast(reply.message);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Overdue Tasks")}
        sub={<>{t("Requires immediate attention")} · {tn("{count} item", "{count} items", tasks.length)}</>}
        back={{ to: "/tasks", label: t("Back to Tasks") }}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && tasks.length === 0 && (
        <EmptyState
          title={t("No Overdue Tasks!")}
          text={t("Great job! All tasks are currently on schedule.")}
          page
        >
          <LinkButton to="/tasks" variant="primary">{t("View All Tasks")}</LinkButton>
        </EmptyState>
      )}
      {tasks.length > 0 && (
        <>
          <div className="card" role="status">
            <p>{t("There are {count} overdue tasks that require immediate attention. Please review and update these tasks to prevent further delays.", { count: tasks.length })}</p>
          </div>
          <Grid min={18}>
            {tasks.map((task) => (
              <Card key={task.id}>
                <Stack>
                  <div className="row between">
                    <Badge tone="bad">{t("Overdue")}</Badge>
                    {task.priority_display && <Badge tone="warn">{task.priority_display}</Badge>}
                  </div>
                  <h3><LinkButton to={`/tasks/${task.id}`}>{task.name}</LinkButton></h3>
                  {task.description && <p className="muted" data-raw="">{task.description.length > 100 ? `${task.description.slice(0, 100)}…` : task.description}</p>}
                  <Stack gap="small">
                    <div><Data>{task.project_name}</Data></div>
                    <div>
                      {task.assignees && task.assignees.length > 0
                        ? task.assignees.map((a) => a.display_name).join(", ")
                        : <span className="muted">{t("Unassigned")}</span>}
                    </div>
                    <div><strong>{t("Due")}: </strong><DateText value={task.due_date} /></div>
                    {task.estimated_hours !== null && <div>{t("Est:")} <Hours hours={task.estimated_hours} /></div>}
                    {task.total_hours > 0 && <div>{t("Actual:")} <Hours hours={task.total_hours} /></div>}
                  </Stack>
                  {task.estimated_hours !== null && task.estimated_hours > 0 && task.total_hours > 0 && (
                    <Stack gap="small">
                      <div className="row between">
                        <span>{t("Progress")}</span>
                        <span data-fmt="">{task.progress_percentage}%</span>
                      </div>
                      <Progress value={task.progress_percentage} label={t("Progress")} />
                    </Stack>
                  )}
                  <div className="row">
                    <LinkButton to={`/tasks/${task.id}`} small>{t("View")}</LinkButton>
                    <LinkButton to={`/tasks/${task.id}/edit`} small>{t("Edit")}</LinkButton>
                    <Button small variant="primary" onClick={() => void startTimer(task)}>{t("Timer")}</Button>
                  </div>
                </Stack>
              </Card>
            ))}
          </Grid>
          <Card title={t("Bulk Actions")}>
            <Grid min={18}>
              <Stack gap="small">
                <h3>{t("Update Due Dates")}</h3>
                <p className="muted">{t("Extend due dates for multiple tasks at once")}</p>
                <div><Button onClick={() => setBulk("due")}>{t("Extend Due Dates")}</Button></div>
              </Stack>
              <Stack gap="small">
                <h3>{t("Priority Management")}</h3>
                <p className="muted">{t("Adjust priorities for overdue tasks")}</p>
                <div><Button onClick={() => setBulk("priority")}>{t("Adjust Priorities")}</Button></div>
              </Stack>
            </Grid>
          </Card>
        </>
      )}
      <Dialog open={bulk === "due"} title={t("Extend Due Dates")} onClose={() => setBulk(null)}>
        <Form
          fields={[{ name: "due_date", label: t("New due date"), type: "date", required: true }]}
          submitLabel={t("Extend Due Dates")}
          cancelLabel={t("Cancel")}
          onCancel={() => setBulk(null)}
          onSubmit={extend}
          noGuard
        />
      </Dialog>
      <Dialog open={bulk === "priority"} title={t("Adjust Priorities")} onClose={() => setBulk(null)}>
        <Form
          fields={[{ name: "priority", label: t("New priority"), type: "choice", required: true, options: PRIORITIES }]}
          submitLabel={t("Adjust Priorities")}
          cancelLabel={t("Cancel")}
          onCancel={() => setBulk(null)}
          onSubmit={priorities}
          noGuard
        />
      </Dialog>
    </Stack>
  );
}
