import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Facts,
  Form,
  Grid,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Progress,
  t,
  useToast,
  type Values,
} from "../../kit";
import { fieldsFor, selectedProjectId, taskInputFromForm, taskValues } from "./fields.ts";
import { optionsApi, tasksApi } from "./parts.tsx";
import type { Task, TaskDetail, TaskOptions } from "./types/index.ts";

export default function TaskEdit() {
  const { id } = useParams();
  const detail = useQuery({
    queryKey: ["tasks", "one", id],
    queryFn: () => api.get<TaskDetail>(`${tasksApi}/${id}`),
    enabled: Boolean(id),
  });
  const options = useQuery({ queryKey: ["tasks", "options"], queryFn: () => api.get<TaskOptions>(optionsApi) });
  if (detail.isPending || options.isPending) return <Loading />;
  if (detail.error) return <ErrorBox error={detail.error} retry={() => void detail.refetch()} />;
  if (options.error) return <ErrorBox error={options.error} retry={() => void options.refetch()} />;
  return <EditForm task={detail.data.task} options={options.data} />;
}

function EditForm({ task, options }: { task: Task; options: TaskOptions }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const initial = taskValues(task);
  const [live, setLive] = useState<Values>(initial);
  const fields = fieldsFor(options, live, task);

  const save = async (values: Values) => {
    const projectId = selectedProjectId(values);
    if (projectId === null) return;
    const reply = await api.put<{ entries_moved?: number; entries_stayed?: number }>(`${tasksApi}/${task.id}`, taskInputFromForm(values, options, projectId));
    await Promise.all([
      client.invalidateQueries({ queryKey: ["tasks"] }),
      client.invalidateQueries({ queryKey: ["my-tasks"] }),
      client.invalidateQueries({ queryKey: ["time-entries"] }),
    ]);
    if (projectId !== task.project_id && (reply.entries_moved !== undefined || reply.entries_stayed !== undefined)) {
      toast(t("Moved {moved} time entries to the new project. {stayed} stayed.", { moved: reply.entries_moved ?? 0, stayed: reply.entries_stayed ?? 0 }));
    } else {
      toast(t("Task updated successfully"));
    }
    await navigate(`/tasks/${task.id}`);
  };

  return (
    <>
      <PageHead
        title={t("Edit Task")}
        sub={task.name}
        back={{ to: `/tasks/${task.id}`, label: t("Back to Task") }}
      />
      <Grid min={20}>
        <Card>
          <Form
            fields={fields}
            values={initial}
            submitLabel={t("Update Task")}
            onCancel={() => void navigate(`/tasks/${task.id}`)}
            onChange={setLive}
            onSubmit={save}
          />
        </Card>
        <Card title={t("Progress")}>
          <Facts
            items={[
              [t("Estimate used"), <span data-fmt="">{task.progress_percentage}%</span>],
              [t("Actual"), <Hours hours={task.total_hours} />],
              [t("Estimated"), <Hours hours={task.estimated_hours} />],
              [t("Billable"), <Hours hours={task.total_billable_hours} />],
            ]}
          />
          <Progress value={task.progress_percentage} label={t("Progress")} />
          <p><LinkButton to={`/tasks/${task.id}`} small>{t("Back to Task")}</LinkButton></p>
        </Card>
      </Grid>
    </>
  );
}
