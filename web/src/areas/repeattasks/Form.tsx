import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { API, frequencyOptions, priorityOptions } from "./parts.tsx";
import type { Options, RecurringTask } from "./types/index.ts";

export default function RecurringTaskForm() {
  const { id } = useParams();
  const editing = Boolean(id);
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const options = useQuery({
    queryKey: ["recurring_tasks", "options"],
    queryFn: () => api.get<Options>(`${API}/options`),
  });
  const task = useQuery({
    queryKey: ["recurring_tasks", "one", id],
    queryFn: () => api.get<{ recurring_task: RecurringTask }>(`${API}/${id}`),
    enabled: editing,
  });
  if (options.isPending || (editing && task.isPending)) return <Loading />;
  if (options.error || task.error) {
    return (
      <ErrorBox
        error={options.error ?? task.error}
        retry={() => {
          void options.refetch();
          void task.refetch();
        }}
      />
    );
  }
  const data = options.data;
  const current = task.data?.recurring_task;
  const fields: Field[] = [
    {
      name: "name",
      label: t("Task Name Template"),
      type: "text",
      required: true,
      maxLength: 200,
      placeholder: t("e.g., Weekly Team Meeting"),
      help: t("This will be used as the base name for created tasks"),
    },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      required: true,
      placeholder: t("Select a project"),
      options: (data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name })),
    },
    { name: "description", label: t("Description"), type: "textarea" },
    {
      name: "frequency",
      label: t("Frequency"),
      type: "choice",
      required: true,
      options: frequencyOptions(),
    },
    {
      name: "interval",
      label: t("Interval"),
      type: "number",
      help: t("Repeat every N periods (e.g., every 2 weeks)"),
    },
    { name: "next_run_date", label: t("Next Run Date"), type: "date", required: true },
    {
      name: "end_date",
      label: t("End Date"),
      type: "date",
      help: t("Optional: Stop creating tasks after this date"),
    },
    {
      name: "priority",
      label: t("Priority"),
      type: "choice",
      options: priorityOptions(),
    },
    { name: "estimated_hours", label: t("Estimated Hours"), type: "hours", unit: "decimal" },
    {
      name: "assignee_ids",
      label: t("Assign To"),
      type: "multi",
      options: (data?.users ?? []).map((u) => ({ value: u.id, label: u.display_name })),
    },
    {
      name: "auto_assign",
      label: t("Auto-assign to creator"),
      type: "switch",
    },
  ];
  const values: Values = current
    ? {
        name: current.name,
        project_id: String(current.project_id),
        description: current.description ?? "",
        frequency: current.frequency,
        interval: current.interval,
        next_run_date: current.next_run_date,
        end_date: current.end_date ?? "",
        priority: current.priority,
        estimated_hours: current.estimated_hours ?? "",
        assignee_ids: current.assignee_ids,
        auto_assign: current.auto_assign,
      }
    : {
        frequency: "daily",
        interval: 1,
        priority: "medium",
        assignee_ids: [],
        auto_assign: false,
      };

  const save = async (form: Values) => {
    const body = {
      name: form.name,
      project_id: form.project_id ? Number(form.project_id) : null,
      description: form.description || null,
      frequency: form.frequency,
      interval: form.interval === null || form.interval === "" ? 1 : Number(form.interval),
      next_run_date: form.next_run_date,
      end_date: form.end_date || null,
      task_name_template: form.name,
      priority: form.priority,
      estimated_hours:
        form.estimated_hours === null || form.estimated_hours === "" ? null : form.estimated_hours,
      assignee_ids: (form.assignee_ids as number[] | undefined) ?? [],
      auto_assign: Boolean(form.auto_assign),
    };
    if (editing) {
      await api.put(`${API}/${id}`, body);
      toast(t("Recurring task updated successfully"));
      await client.invalidateQueries({ queryKey: ["recurring_tasks"] });
      await navigate(`/recurring-tasks/${id}`);
    } else {
      await api.post(API, body);
      toast(t("Recurring task created successfully"));
      await client.invalidateQueries({ queryKey: ["recurring_tasks"] });
      await navigate("/recurring-tasks");
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Recurring Task") : t("Create Recurring Task")}
        sub={editing ? <span data-raw="">{current?.name}</span> : t("Set up automated task creation")}
        back={{ to: "/recurring-tasks", label: t("Recurring Tasks") }}
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={t("Save")}
          onCancel={() => void navigate("/recurring-tasks")}
          onSubmit={save}
        />
      </Card>
    </Stack>
  );
}
