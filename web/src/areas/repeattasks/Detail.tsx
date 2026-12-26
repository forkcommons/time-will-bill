import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Grid,
  Hours,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useLive,
  useToast,
} from "../../kit";
import { API, priorityLabel, repeatLabel } from "./parts.tsx";
import type { RecurringTask } from "./types/index.ts";

export default function RecurringTaskDetail() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const query = useQuery({
    queryKey: ["recurring_tasks", "one", id],
    queryFn: () => api.get<{ recurring_task: RecurringTask }>(`${API}/${id}`),
    enabled: Boolean(id),
  });
  useLive("recurring_task.", () => void query.refetch());
  if (!query.data) {
    return query.error ? (
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
    ) : (
      <Loading />
    );
  }
  const task = query.data.recurring_task;
  const assigneeNames = task.assignees.map((a) => a.display_name).join(", ");

  const remove = async () => {
    await api.del(`${API}/${task.id}`);
    toast(t("Recurring task deleted"));
    await navigate("/recurring-tasks");
    await client.invalidateQueries({
      queryKey: ["recurring_tasks"],
      predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(task.id)),
    });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={task.name}
        raw
        sub={t("Recurring Task Template")}
        back={{ to: "/recurring-tasks", label: t("Recurring Tasks") }}
        actions={
          <>
            <LinkButton to={`/recurring-tasks/${task.id}/edit`} variant="primary">
              {t("Edit")}
            </LinkButton>
            <Button variant="danger" onClick={() => setAsking(true)}>
              {t("Delete")}
            </Button>
          </>
        }
      />
      <Grid min={16}>
        <Card title={t("Template Details")}>
          <Facts
            items={[
              [
                t("Project"),
                task.project_name ? <Data>{task.project_name}</Data> : t("No project"),
              ],
              [t("Frequency"), repeatLabel(task)],
              [t("Next Run Date"), <DateText value={task.next_run_date} />],
              [t("End Date"), task.end_date ? <DateText value={task.end_date} /> : t("Not set")],
              [
                t("Status"),
                <Badge tone={task.is_active ? "good" : "neutral"}>
                  {task.is_active ? t("Active") : t("Inactive")}
                </Badge>,
              ],
              [t("Tasks Created"), <Num value={task.tasks_created_count} />],
              [
                t("Last Run"),
                task.last_created_at ? <DateText value={task.last_created_at} /> : t("Never"),
              ],
            ]}
          />
        </Card>
        <Card title={t("Task Settings")}>
          <Facts
            items={[
              [t("Priority"), priorityLabel(task.priority)],
              [
                t("Estimated Hours"),
                task.estimated_hours !== null ? (
                  <Hours hours={task.estimated_hours} />
                ) : (
                  t("Not set")
                ),
              ],
              [
                t("Assigned To"),
                assigneeNames
                  ? assigneeNames
                  : task.auto_assign
                    ? t("Creator (auto-assign)")
                    : t("Unassigned"),
              ],
              [t("Auto-assign to creator"), task.auto_assign ? t("Yes") : t("No")],
              [
                t("Task Name Template"),
                <Data>{task.task_name_template}</Data>,
              ],
            ]}
          />
        </Card>
      </Grid>
      {task.description && (
        <Card title={t("Description")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>
            {task.description}
          </p>
        </Card>
      )}
      <ConfirmDelete
        open={asking}
        title={t("Delete Recurring Task")}
        lost={t("The template \"{name}\" will be deleted. Tasks it already made stay.", {
          name: task.name,
        })}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
