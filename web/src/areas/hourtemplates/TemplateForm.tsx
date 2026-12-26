import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, DateText, ErrorBox, Facts, Form, Loading, PageHead, Stack, t, useToast, type Field, type Page, type Values } from "../../kit";
import type { Project } from "../projects/types/index.ts";
import type { Task } from "../tasks/types/index.ts";
import { templatesApi } from "./parts.tsx";
import type { Template } from "./types/index.ts";

function Inner({ template, projects, templateId }: { template: Template | null; projects: Project[]; templateId: number | null }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [projectId, setProjectId] = useState(String(template?.project_id ?? ""));
  const tasks = useQuery({
    queryKey: ["hourtemplates", "tasks", projectId],
    queryFn: () => api.get<{ items: Task[] }>("/api/v1/tasks", { project_id: projectId, per_page: 100 }),
    enabled: Boolean(projectId),
  });
  const fields: Field[] = [
    {
      name: "name",
      label: t("Template Name"),
      type: "text",
      required: true,
      placeholder: t("e.g., Daily Standup, Client Meeting"),
      maxLength: 200,
    },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      placeholder: t("No project"),
      options: projects.map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice",
      placeholder: t("No task"),
      options: (tasks.data?.items ?? []).map((task) => ({ value: String(task.id), label: task.name })),
      help: t("Select a project first to load tasks"),
    },
    {
      name: "default_duration",
      label: t("Default Duration (hours)"),
      type: "hours",
      placeholder: t("e.g., 1.0, 0.5"),
      help: t("Leave empty for manual timer start/stop"),
    },
    {
      name: "default_notes",
      label: t("Default Notes"),
      type: "textarea",
      placeholder: t("Pre-fill notes for this type of time entry"),
      maxLength: 5000,
    },
    {
      name: "tags",
      label: t("Tags"),
      type: "text",
      placeholder: t("e.g., meeting, development, admin"),
      help: t("Comma-separated tags"),
    },
  ];
  const submit = async (values: Values) => {
    const pid = values.project_id ? Number(values.project_id) : null;
    const taskList = tasks.data?.items ?? [];
    const tid = values.task_id && taskList.some((task) => task.id === Number(values.task_id)) ? Number(values.task_id) : null;
    const hoursText = values.default_duration === null || values.default_duration === undefined ? "" : String(values.default_duration).trim();
    const minutes = hoursText === "" ? null : Math.trunc(Number(hoursText) * 60);
    const body = {
      name: String(values.name).trim(),
      project_id: pid,
      task_id: tid,
      default_duration_minutes: minutes,
      default_notes: values.default_notes ? String(values.default_notes) : null,
      tags: values.tags ? String(values.tags) : null,
    };
    if (templateId === null) {
      await api.post(templatesApi, body);
      toast(t("Template created successfully"));
      await client.invalidateQueries({ queryKey: ["hourtemplates"] });
      await navigate("/templates");
    } else {
      await api.put(`${templatesApi}/${templateId}`, body);
      toast(t("Template updated successfully"));
      await client.invalidateQueries({ queryKey: ["hourtemplates"] });
      await navigate(`/templates/${templateId}`);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={templateId === null ? t("Create Time Entry Template") : t("Edit Template")}
        sub={templateId === null ? t("Set up a reusable template for quick time tracking") : t("Modify your time entry template")}
        back={{ to: "/templates", label: t("Back to Templates") }}
      />
      <Card>
        <Form
          fields={fields}
          values={{
            name: template?.name ?? "",
            project_id: template?.project_id ? String(template.project_id) : "",
            task_id: template?.task_id ? String(template.task_id) : "",
            default_duration: template?.default_duration ?? "",
            default_notes: template?.default_notes ?? "",
            tags: template?.tags ?? "",
          }}
          submitLabel={templateId === null ? t("Create Template") : t("Save Changes")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/templates")}
          onChange={(values) => {
            const next = String(values.project_id ?? "");
            if (next !== projectId) setProjectId(next);
          }}
          onSubmit={submit}
        />
      </Card>
      {template && (
        <Card>
          <Facts
            items={[
              [t("Times Used"), template.usage_count],
              [t("Last Used"), <DateText value={template.last_used_at} />],
            ]}
          />
          <p className="muted">{t("This template has been used {count} times", { count: template.usage_count })}</p>
        </Card>
      )}
    </Stack>
  );
}

export default function TemplateForm() {
  const { id } = useParams();
  const templateId = id ? Number(id) : null;
  const projects = useQuery({
    queryKey: ["hourtemplates", "projects"],
    queryFn: () => api.get<Page<Project>>("/api/v1/projects", { status: "active", per_page: 100 }),
  });
  const template = useQuery({
    queryKey: ["hourtemplates", "one", id],
    queryFn: () => api.get<{ template: Template }>(`${templatesApi}/${id}`),
    enabled: templateId !== null,
  });
  if (projects.error) return <ErrorBox error={projects.error} retry={() => void projects.refetch()} />;
  if (templateId !== null && template.error) return <ErrorBox error={template.error} retry={() => void template.refetch()} />;
  if (projects.isPending || (templateId !== null && template.isPending)) return <Loading />;
  return <Inner template={template.data?.template ?? null} projects={projects.data?.items ?? []} templateId={templateId} />;
}
