// Log time manually (or duplicate an entry): project or client, task, start/end or worked time, break.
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
import { AiSuggestions, addSecondsLocal, entriesApi, hm, localParts, parseDurationText, showBudgetWarnings, showNotice, todayIn, useTimeZone, type AiSuggestion, type BudgetWarning, type SaveNotice } from "./parts.tsx";
import type { Entry, FormOptions, TaskOption } from "./types/index.ts";

export default function ManualPage() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const me = useMe();
  const tz = useTimeZone();
  const [params] = useSearchParams();
  const duplicateId = Number(params.get("duplicate") ?? "") || null;
  const templateId = Number(params.get("template") ?? "") || null;
  const options = useQuery({ queryKey: ["time-entries", "options"], queryFn: () => api.get<FormOptions>(`${entriesApi}/options`) });
  const tagSuggestions = useQuery({ queryKey: ["tags"], queryFn: () => api.get<{ tags: string[] }>("/api/v1/tags", { limit: 30 }) });
  const duplicate = useQuery({
    queryKey: ["time-entries", "one", duplicateId],
    queryFn: () => api.get<{ time_entry: Entry }>(`${entriesApi}/${duplicateId}`),
    enabled: Boolean(duplicateId),
  });
  const [projectId, setProjectId] = useState<string | null>(params.get("project_id"));
  const [picked, setPicked] = useState<AiSuggestion | null>(null);
  const [pickCount, setPickCount] = useState(0);
  const tasks = useQuery({
    queryKey: ["timesheet", "tasks", projectId],
    queryFn: () => api.get<{ tasks: TaskOption[] }>(`/api/v1/timesheet/projects/${projectId}/tasks`),
    enabled: Boolean(projectId),
    retry: false,
  });

  if (options.isPending || (duplicateId && duplicate.isPending)) return <Loading />;
  if (options.error || !options.data) return <ErrorBox error={options.error} retry={() => void options.refetch()} />;
  const data = options.data;
  const original = duplicate.data?.time_entry ?? null;
  const template = templateId ? data.templates.find((tpl) => tpl.id === templateId) ?? null : null;
  const today = todayIn(tz);
  const currentProject = projectId ?? (original?.project_id ? String(original.project_id) : template?.project_id ? String(template.project_id) : params.get("project_id") ?? "");

  const fields: Field[] = [
    ...(me.user.is_admin
      ? ([
          {
            name: "user_id",
            label: t("Log time for"),
            type: "choice",
            options: data.users.map((u) => ({ value: String(u.id), label: u.display_name })),
            help: t("As admin, you can create entries for other users"),
          },
        ] as Field[])
      : []),
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      options: data.projects.map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name })),
    },
    {
      name: "client_id",
      label: t("Client (no project)"),
      type: "choice",
      options: data.clients.map((c) => ({ value: String(c.id), label: c.name })),
      help: t("Choose a project, or a client for time without a project."),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice",
      options: [{ value: "0", label: t("No task") }, ...(tasks.data?.tasks ?? []).map((task) => ({ value: String(task.id), label: task.name }))],
    },
    { name: "start_date", label: t("Start date"), type: "date", help: t("For a duration only, this is the day the hours go on.") },
    { name: "start_time", label: t("Start time"), type: "time" },
    { name: "end_date", label: t("End date"), type: "date" },
    { name: "end_time", label: t("End time"), type: "time" },
    { name: "worked_time", label: t("Worked time"), type: "text", help: t("Enter 1:30, 1.5 or 90m. Use this with no end time to log a duration.") },
    {
      name: "break_time",
      label: t("Break"),
      type: "text",
      help: t("Enter 1:30, 1.5 or 90m."),
      suggest: {
        label: t("Suggest"),
        value: (current) => {
          const workedText = String(current.worked_time ?? "").trim();
          let seconds: number | null = workedText ? parseDurationText(workedText) : null;
          if (seconds === null) {
            const sd = String(current.start_date ?? "");
            const st = String(current.start_time ?? "");
            const ed = String(current.end_date ?? "");
            const et = String(current.end_time ?? "");
            if (sd && st && ed && et) {
              const start = Date.parse(`${sd}T${st}:00`);
              const end = Date.parse(`${ed}T${et}:00`);
              if (Number.isFinite(start) && Number.isFinite(end) && end > start) seconds = (end - start) / 1000;
            }
          }
          if (seconds === null || seconds <= 0) return "";
          const hours = seconds / 3600;
          const rule = data.break_rule;
          const minutes = hours >= rule.after_hours_2 ? rule.minutes_2 : hours >= rule.after_hours_1 ? rule.minutes_1 : 0;
          return minutes > 0 ? hm(minutes * 60) : "";
        },
      },
    },
    { name: "notes", label: t("Notes"), type: "textarea", maxLength: 5000 },
    { name: "tags", label: t("Tags"), type: "tags", suggestions: tagSuggestions.data?.tags ?? [] },
    { name: "billable", label: t("Billable"), type: "switch" },
  ];

  const startParts = original ? localParts(original.start_time, tz) : { date: today, time: "" };
  const values: Record<string, unknown> = {
    user_id: me.user.is_admin ? String(me.user.id) : undefined,
    project_id: picked?.project_id ? String(picked.project_id) : currentProject,
    client_id: picked ? "" : original?.client_id ? String(original.client_id) : params.get("client_id") ?? "",
    task_id: picked ? (picked.task_id ? String(picked.task_id) : "0") : original?.task_id ? String(original.task_id) : template?.task_id ? String(template.task_id) : params.get("task_id") ?? "0",
    start_date: startParts.date,
    start_time: startParts.time,
    end_date: today,
    end_time: "",
    worked_time: "",
    break_time: original?.break_seconds ? hm(original.break_seconds) : "",
    notes: picked ? picked.notes : original?.notes ?? template?.default_notes ?? "",
    tags: picked ? picked.tags.split(",").map((x) => x.trim()).filter(Boolean) : original?.tag_list ?? (template?.tags ? template.tags.split(",").map((x) => x.trim()).filter(Boolean) : []),
    billable: picked ? picked.billable : original?.billable ?? template?.billable ?? true,
  };

  const submit = async (next: Record<string, unknown>) => {
    const project = next.project_id ? Number(next.project_id) : null;
    const clientId = next.client_id ? Number(next.client_id) : null;
    if (!project && !clientId) throw new Error(t("Either a project or a client must be selected"));
    const startDate = String(next.start_date ?? "");
    const startTime = String(next.start_time ?? "");
    const endDate = String(next.end_date ?? "");
    const endTime = String(next.end_time ?? "");
    const workedText = String(next.worked_time ?? "").trim();
    const breakText = String(next.break_time ?? "").trim();
    const breakSeconds = breakText ? parseDurationText(breakText) : 0;
    if (breakSeconds === null) throw new Error(t("Enter the break as 1:30, 1.5 or 45m"));
    const worked = workedText ? parseDurationText(workedText) : null;
    if (workedText && (worked === null || worked <= 0)) throw new Error(t("Enter the worked time as 1:30, 1.5 or 90m"));
    const hasStart = Boolean(startDate && startTime);
    const hasEnd = Boolean(endDate && endTime);
    const body: Record<string, unknown> = {
      project_id: project,
      client_id: project ? null : clientId,
      task_id: project ? Number(next.task_id || 0) || null : null,
      notes: next.notes ?? "",
      tags: Array.isArray(next.tags) ? (next.tags as string[]).join(", ") : "",
      billable: Boolean(next.billable),
      break_seconds: breakSeconds,
      source: "manual",
    };
    if (me.user.is_admin && next.user_id) body.user_id = Number(next.user_id);
    if (hasStart && hasEnd) {
      body.start_time = `${startDate}T${startTime}`;
      body.end_time = `${endDate}T${endTime}`;
      if (worked !== null) body.duration_seconds = Math.max(0, worked - breakSeconds);
    } else if (hasStart && worked !== null) {
      const end = addSecondsLocal(startDate, startTime, worked);
      body.start_time = `${startDate}T${startTime}`;
      body.end_time = `${end.date}T${end.time}`;
      body.duration_seconds = Math.max(0, worked - breakSeconds);
    } else if (!hasStart && worked !== null) {
      body.date = startDate || today;
      body.duration_seconds = Math.max(0, worked - breakSeconds);
    } else {
      throw new Error(t("Please provide either start/end date+time or a worked time duration (HH:MM)."));
    }
    const reply = await api.post<{ notice?: SaveNotice | null; warnings?: BudgetWarning[] }>(entriesApi, body);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["time-entries"] }),
      client.invalidateQueries({ queryKey: ["timesheet"] }),
      client.invalidateQueries({ queryKey: ["timer-page"] }),
      client.invalidateQueries({ queryKey: ["timer-status"] }),
    ]);
    toast(t("Manual entry created."));
    showNotice(toast, reply?.notice);
    showBudgetWarnings(toast, reply?.warnings);
    await navigate("/time-entries");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={original ? t("Duplicate Time Entry") : t("Log Time Manually")}
        sub={original ? t("Create a copy of a previous entry with new times") : t("Create a new time entry")}
        back={{ to: "/time-entries", label: t("Time Entries") }}
      />
      {original && (
        <Card title={t("Duplicating entry")}>
          <p>
            <strong><span data-raw="">{original.project || original.client || t("No project")}</span></strong>
            {original.task && <> · <span data-raw="">{original.task}</span></>}
            {" · "}
            <span className="num" data-fmt="">{hm(original.seconds)}</span>
          </p>
          {original.notes && <p className="muted"><span data-raw="">{original.notes}</span></p>}
        </Card>
      )}
      <AiSuggestions
        onPick={(suggestion) => {
          setPicked(suggestion);
          setPickCount((n) => n + 1);
          if (suggestion.project_id) setProjectId(String(suggestion.project_id));
        }}
      />
      <Card>
        <Form
          key={`manual-${pickCount}`}
          fields={fields}
          values={values}
          submitLabel={t("Log Time")}
          cancelLabel={t("Clear")}
          onCancel={() => void navigate("/time-entries")}
          onChange={(next) => {
            const chosen = String(next.project_id ?? "");
            if (chosen !== projectId) setProjectId(chosen);
          }}
          onSubmit={submit}
        />
      </Card>
    </Stack>
  );
}
