// Bulk entry: the same hours on many days.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearchParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useMe,
  useToast,
  type Field,
} from "../../kit";
import { entriesApi } from "./parts.tsx";
import type { FormOptions, TaskOption } from "./types/index.ts";

export default function BulkPage() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const me = useMe();
  const [params] = useSearchParams();
  const options = useQuery({ queryKey: ["time-entries", "options"], queryFn: () => api.get<FormOptions>(`${entriesApi}/options`) });
  const tagSuggestions = useQuery({ queryKey: ["tags"], queryFn: () => api.get<{ tags: string[] }>("/api/v1/tags", { limit: 30 }) });
  const [projectId, setProjectId] = useState<string | null>(params.get("project_id"));
  const tasks = useQuery({
    queryKey: ["timesheet", "tasks", projectId],
    queryFn: () => api.get<{ tasks: TaskOption[] }>(`/api/v1/timesheet/projects/${projectId}/tasks`),
    enabled: Boolean(projectId),
    retry: false,
  });

  if (options.isPending) return <Loading />;
  if (options.error || !options.data) return <ErrorBox error={options.error} retry={() => void options.refetch()} />;
  const data = options.data;

  const fields: Field[] = [
    ...(me.user.is_admin
      ? ([
          {
            name: "user_id",
            label: t("Log time for"),
            type: "choice",
            options: data.users.map((u) => ({ value: String(u.id), label: u.display_name })),
          },
        ] as Field[])
      : []),
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      required: true,
      options: data.projects.map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name })),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice",
      options: [{ value: "0", label: t("No task") }, ...(tasks.data?.tasks ?? []).map((task) => ({ value: String(task.id), label: task.name }))],
    },
    { name: "start_date", label: t("Start date"), type: "date", required: true },
    { name: "end_date", label: t("End date"), type: "date", required: true },
    { name: "start_time", label: t("Start time"), type: "time", required: true },
    { name: "end_time", label: t("End time"), type: "time", required: true },
    { name: "skip_weekends", label: t("Skip weekends"), type: "switch" },
    { name: "notes", label: t("Notes"), type: "textarea", maxLength: 5000 },
    { name: "tags", label: t("Tags"), type: "tags", suggestions: tagSuggestions.data?.tags ?? [] },
    { name: "billable", label: t("Billable"), type: "switch" },
  ];

  return (
    <Stack gap="large">
      <PageHead
        title={t("Bulk Time Entry")}
        sub={t("Create the same entry on many days")}
        back={{ to: "/time-entries", label: t("Time Entries") }}
      />
      <Card>
        <Form
          fields={fields}
          values={{
            user_id: me.user.is_admin ? String(me.user.id) : undefined,
            project_id: params.get("project_id") ?? "",
            task_id: params.get("task_id") ?? "0",
            skip_weekends: true,
            billable: true,
            tags: [],
          }}
          submitLabel={t("Create Entries")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/time-entries")}
          onChange={(next) => {
            const chosen = String(next.project_id ?? "");
            if (chosen !== projectId) setProjectId(chosen);
          }}
          onSubmit={async (next) => {
            const reply = await api.post<{ created: number }>(`${entriesApi}/bulk-create`, {
              user_id: me.user.is_admin && next.user_id ? Number(next.user_id) : null,
              project_id: Number(next.project_id),
              task_id: Number(next.task_id || 0),
              start_date: next.start_date,
              end_date: next.end_date,
              start_time: next.start_time,
              end_time: next.end_time,
              skip_weekends: Boolean(next.skip_weekends),
              notes: next.notes ?? "",
              tags: Array.isArray(next.tags) ? (next.tags as string[]).join(", ") : "",
              billable: Boolean(next.billable),
            });
            await Promise.all([
              client.invalidateQueries({ queryKey: ["time-entries"] }),
              client.invalidateQueries({ queryKey: ["timesheet"] }),
            ]);
            toast(t("{count} entries created", { count: reply.created }));
            await navigate("/time-entries");
          }}
        />
      </Card>
    </Stack>
  );
}
