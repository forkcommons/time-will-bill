import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearchParams } from "react-router";
import { api, Card, ErrorBox, Form, Grid, LinkButton, Loading, PageHead, t, useToast, type Values } from "../../kit";
import { fieldsFor, selectedProjectId, taskInputFromForm } from "./fields.ts";
import { optionsApi, tasksApi } from "./parts.tsx";
import type { Task, TaskOptions } from "./types/index.ts";

/** Where the old create page went after saving: only these parts of the program. */
const ALLOWED_NEXT = /^\/(kanban|gantt|tasks|projects)(\/|$)/;

export default function TaskCreate() {
  const options = useQuery({ queryKey: ["tasks", "options"], queryFn: () => api.get<TaskOptions>(optionsApi) });
  if (options.isPending) return <Loading />;
  if (options.error) return <ErrorBox error={options.error} retry={() => void options.refetch()} />;
  return <CreateForm options={options.data} />;
}

function CreateForm({ options }: { options: TaskOptions }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [address] = useSearchParams();
  const wanted = Number(address.get("project_id"));
  const prefilled = options.projects.find((p) => p.id === wanted);
  const initial: Values = {
    priority: "medium",
    status: "todo",
    default_billable: "project",
    assignee_ids: [],
    tags: [],
    ...(prefilled ? { project_id: { value: prefilled.id, label: prefilled.name } } : {}),
  };
  const [live, setLive] = useState<Values>(initial);
  const fields = fieldsFor(options, live, undefined);

  const create = async (values: Values) => {
    const projectId = selectedProjectId(values);
    if (projectId === null) return;
    const created = await api.post<{ task: Task }>(tasksApi, taskInputFromForm(values, options, projectId));
    await Promise.all([
      client.invalidateQueries({ queryKey: ["tasks"] }),
      client.invalidateQueries({ queryKey: ["my-tasks"] }),
    ]);
    toast(t("Task created successfully"));
    const next = address.get("next") ?? "";
    await navigate(ALLOWED_NEXT.test(next) ? next : `/tasks/${created.task.id}`);
  };

  return (
    <Grid min={20}>
      <div>
        <PageHead
          title={t("Create Task")}
          sub={t("Add a new task to your project to break down work into manageable components")}
          actions={<LinkButton to="/tasks">{t("Back to Tasks")}</LinkButton>}
        />
        <Card>
          <Form
            fields={fields}
            values={initial}
            submitLabel={t("Create Task")}
            onCancel={() => void navigate("/tasks")}
            onChange={setLive}
            onSubmit={create}
          />
        </Card>
      </div>
      <Card title={t("Task Creation Tips")}>
        <ul>
          <li>{t("Clear Naming: use action verbs and be specific about what needs to be done")}</li>
          <li>{t("Realistic Estimates: think about the steps the task needs")}</li>
          <li>{t("Use Tags: a few words make tasks easy to find later")}</li>
          <li>{t("Set Priorities: urgent and high tasks stand at the top of the list")}</li>
        </ul>
      </Card>
    </Grid>
  );
}
