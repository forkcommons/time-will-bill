import { useState } from "react";
import { useParams, useNavigate } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  ConfirmDelete,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import type { RecurringBlock, RecurringChoices } from "./types/index.ts";

const API = "/api/v1/recurring-blocks";

export default function RecurringEditPage() {
  const params = useParams();
  const id = params.id ?? "";
  const editing = id !== "";
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const choices = useQuery({
    queryKey: ["recurring_blocks", "choices"],
    queryFn: () => api.get<RecurringChoices>(`${API}/choices`),
  });
  const block = useQuery({
    queryKey: ["recurring_blocks", "one", id],
    queryFn: () => api.get<RecurringBlock>(`${API}/${id}`),
    enabled: editing,
  });
  const choicesData = choices.data;
  const current = block.data;
  if (choices.isPending || (editing && block.isPending)) return <Loading />;
  if (choices.error || block.error) {
    return <ErrorBox error={choices.error ?? block.error} retry={() => { void choices.refetch(); void block.refetch(); }} />;
  }

  const fields = [
    {
      name: "name",
      label: t("Name"),
      type: "text" as const,
      required: true,
    },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice" as const,
      required: true,
      options: (choicesData?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice" as const,
      options: (choicesData?.tasks ?? []).map((task) => ({
        value: String(task.id),
        label: `${task.project_name} - ${task.name}`,
      })),
    },
    {
      name: "recurrence",
      label: t("Repeat"),
      type: "choice" as const,
      required: true,
      options: [{ value: "weekly", label: t("Every week") }],
    },
    {
      name: "weekdays",
      label: t("Days of the week"),
      type: "text" as const,
      placeholder: t("mon,wed,fri"),
      help: t("Short names of the days, like mon,wed,fri. Leave empty for every day."),
    },
    { name: "start_time_local", label: t("Start time"), type: "time" as const, required: true },
    { name: "end_time_local", label: t("End time"), type: "time" as const, required: true },
    { name: "starts_on", label: t("Starts on"), type: "date" as const },
    { name: "ends_on", label: t("Ends on"), type: "date" as const },
    {
      name: "is_active",
      label: t("Active"),
      type: "switch" as const,
      help: t("Only active blocks make time entries."),
    },
    {
      name: "billable",
      label: t("Billable"),
      type: "switch" as const,
    },
    { name: "notes", label: t("Notes"), type: "textarea" as const },
    { name: "tags", label: t("Tags"), type: "text" as const },
  ];

  const save = async (values: Values) => {
    const body = {
      ...values,
      project_id: values.project_id === "" ? null : values.project_id,
      task_id: values.task_id === "" ? null : values.task_id,
      starts_on: values.starts_on === "" ? null : values.starts_on,
      ends_on: values.ends_on === "" ? null : values.ends_on,
    };
    if (editing) {
      await api.put(`${API}/${id}`, body);
    } else {
      await api.post(API, body);
    }
    await client.invalidateQueries({ queryKey: ["recurring_blocks"] });
    toast(t("Recurring block saved"));
    await navigate("/recurring-blocks");
  };

  const remove = async () => {
    await api.del(`${API}/${id}`);
    await client.invalidateQueries({ queryKey: ["recurring_blocks"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === id) });
    toast(t("Recurring block deleted"));
    await navigate("/recurring-blocks");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Recurring Block") : t("New Recurring Block")}
        back={{ to: "/recurring-blocks", label: t("Recurring Time Blocks") }}
        actions={
          editing ? (
            <Button variant="danger" onClick={() => setAsking(true)}>
              {t("Delete")}
            </Button>
          ) : undefined
        }
      />
      <Card>
        <Form
          fields={fields}
          values={{
            name: current?.name ?? "",
            project_id: current ? String(current.project_id) : "",
            task_id: current?.task_id != null ? String(current.task_id) : "",
            recurrence: current?.recurrence ?? "weekly",
            weekdays: current?.weekdays ?? "",
            start_time_local: current?.start_time_local ?? "09:00",
            end_time_local: current?.end_time_local ?? "11:00",
            starts_on: current?.starts_on ?? "",
            ends_on: current?.ends_on ?? "",
            is_active: current?.is_active ?? true,
            billable: current?.billable ?? true,
            notes: current?.notes ?? "",
            tags: current?.tags ?? "",
          }}
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/recurring-blocks")}
          onSubmit={save}
        />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Recurring Block")}
        lost={t("The repeat rule is lost. The time entries it already made stay.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
