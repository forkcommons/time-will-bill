// Edit a time entry: project or client, task, times, break, notes, tags, billable, paid, reason.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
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
  useMe,
  useToast,
  type Field,
} from "../../kit";
import { entriesApi, hm, localParts, parseDurationText, showNotice, useTimeZone, type SaveNotice } from "./parts.tsx";
import type { Entry, FormOptions, TaskOption } from "./types/index.ts";

export default function EntryEditPage() {
  const { id: idParam } = useParams();
  const id = Number(idParam);
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const me = useMe();
  const tz = useTimeZone();
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [projectId, setProjectId] = useState<string | null>(null);
  const entry = useQuery({ queryKey: ["time-entries", "one", id], queryFn: () => api.get<{ time_entry: Entry }>(`${entriesApi}/${id}`) });
  const options = useQuery({ queryKey: ["time-entries", "options"], queryFn: () => api.get<FormOptions>(`${entriesApi}/options`) });
  const tagSuggestions = useQuery({ queryKey: ["tags"], queryFn: () => api.get<{ tags: string[] }>("/api/v1/tags", { limit: 30 }) });
  const e = entry.data?.time_entry;
  const currentProject = projectId ?? (e?.project_id ? String(e.project_id) : "");
  const tasks = useQuery({
    queryKey: ["timesheet", "tasks", currentProject],
    queryFn: () => api.get<{ tasks: TaskOption[] }>(`/api/v1/timesheet/projects/${currentProject}/tasks`),
    enabled: Boolean(currentProject),
    retry: false,
  });

  if (entry.isPending || options.isPending) return <Loading />;
  if (entry.error || !e) return <ErrorBox error={entry.error} retry={() => void entry.refetch()} />;

  const start = localParts(e.start_time, tz);
  const end = e.end_time ? localParts(e.end_time, tz) : { date: "", time: "" };

  const fields: Field[] = [
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      options: (options.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name })),
    },
    {
      name: "client_id",
      label: t("Client (no project)"),
      type: "choice",
      options: (options.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
      help: t("Choose a project, or a client for time without a project."),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice",
      options: [{ value: "0", label: t("No task") }, ...(tasks.data?.tasks ?? []).map((task) => ({ value: String(task.id), label: task.name }))],
    },
    { name: "start_date", label: t("Start date"), type: "date", required: true },
    { name: "start_time", label: t("Start time"), type: "time", required: true },
    ...(e.is_active
      ? []
      : ([
          { name: "end_date", label: t("End date"), type: "date", required: true },
          { name: "end_time", label: t("End time"), type: "time", required: true },
          { name: "break_time", label: t("Break"), type: "text", help: t("Enter 1:30, 1.5 or 90m. Leave empty for no break.") },
        ] as Field[])),
    { name: "notes", label: t("Notes"), type: "textarea", maxLength: 5000 },
    { name: "tags", label: t("Tags"), type: "tags", suggestions: tagSuggestions.data?.tags ?? [] },
    { name: "billable", label: t("Billable"), type: "switch" },
    { name: "paid", label: t("Paid"), type: "switch" },
    { name: "invoice_number", label: t("Invoice reference"), type: "text", maxLength: 100 },
    ...(me.user.is_admin
      ? ([
          {
            name: "source",
            label: t("Source"),
            type: "choice",
            options: ["manual", "auto", "api", "agent", "template", "bulk", "import", "toggl", "harvest"].map((s) => ({ value: s, label: s })),
          },
        ] as Field[])
      : []),
    { name: "reason", label: t("Reason for the change"), type: "text", maxLength: 500 },
  ];

  const values: Record<string, unknown> = {
    project_id: e.project_id ? String(e.project_id) : "",
    client_id: e.client_id ? String(e.client_id) : "",
    task_id: e.task_id ? String(e.task_id) : "0",
    start_date: start.date,
    start_time: start.time,
    end_date: end.date,
    end_time: end.time,
    break_time: e.break_seconds ? hm(e.break_seconds) : "",
    notes: e.notes ?? "",
    tags: e.tag_list,
    billable: e.billable,
    paid: e.paid,
    invoice_number: e.invoice_number ?? "",
    source: e.source,
    reason: "",
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit time entry")}
        back={{ to: `/time-entries/${e.id}`, label: t("Time entry") }}
        actions={<Button variant="danger" onClick={() => setDeleteOpen(true)}>{t("Delete")}</Button>}
      />
      <Card>
        <Form
          key={`${e.id}-${e.updated_at}`}
          fields={fields}
          values={values}
          submitLabel={t("Save Changes")}
          onCancel={() => void navigate(`/time-entries/${e.id}`)}
          onChange={(next) => {
            if (next.project_id !== undefined && String(next.project_id ?? "") !== projectId) {
              setProjectId(String(next.project_id ?? ""));
            }
          }}
          onSubmit={async (next) => {
            const project = next.project_id ? Number(next.project_id) : null;
            const clientId = next.client_id ? Number(next.client_id) : null;
            if (!project && !clientId) throw new Error(t("Select either a project or a client"));
            const body: Record<string, unknown> = {
              task_id: Number(next.task_id || 0),
              notes: next.notes ?? "",
              tags: Array.isArray(next.tags) ? (next.tags as string[]).join(", ") : "",
              billable: Boolean(next.billable),
              paid: Boolean(next.paid),
              invoice_number: next.invoice_number ?? "",
              reason: next.reason || null,
              start_time: `${next.start_date}T${next.start_time}`,
            };
            if (project) {
              body.project_id = project;
              body.client_id = null;
            } else {
              body.client_id = clientId;
            }
            if (me.user.is_admin && next.source) body.source = next.source;
            if (!e.is_active) {
              body.end_time = `${next.end_date}T${next.end_time}`;
              const breakText = String(next.break_time ?? "").trim();
              if (breakText) {
                const seconds = parseDurationText(breakText);
                if (seconds === null || seconds < 0) throw new Error(t("Enter the break as 1:30, 1.5 or 45m"));
                body.break_seconds = seconds;
              } else {
                body.break_seconds = 0;
              }
            }
            const reply = await api.patch<{ notice?: SaveNotice | null }>(`${entriesApi}/${e.id}`, body);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["time-entries"] }),
              client.invalidateQueries({ queryKey: ["timesheet"] }),
            ]);
            toast(t("Timer updated successfully"));
            showNotice(toast, reply?.notice);
            await navigate(`/time-entries/${e.id}`);
          }}
        />
      </Card>
      <ConfirmDelete
        open={deleteOpen}
        title={t("Delete time entry")}
        lost={t("This time entry and its {hours} will be removed.", { hours: hm(e.seconds) })}
        onClose={() => setDeleteOpen(false)}
        onDelete={async () => {
          await api.del(`${entriesApi}/${e.id}`);
          await client.invalidateQueries({ queryKey: ["time-entries"] });
          toast(t("Entry deleted."));
          await navigate("/time-entries");
        }}
      />
    </Stack>
  );
}
