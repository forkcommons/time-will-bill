import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { issuesApi, priorities, statuses } from "./parts.tsx";
import type { Issue, IssueEditView } from "./types/index.ts";

export default function IssueEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["issues", "edit", id],
    queryFn: () => api.get<IssueEditView>(`${issuesApi}/${encodeURIComponent(id)}/edit`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return null;
  const { issue, projects, users } = query.data;
  const fields: Field[] = [
    { name: "title", label: t("Title"), type: "text", required: true, maxLength: 300 },
    { name: "description", label: t("Description"), type: "textarea", maxLength: 5000 },
    { name: "status", label: t("Status"), type: "choice", required: true, options: statuses() },
    { name: "priority", label: t("Priority"), type: "choice", required: true, options: priorities() },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      placeholder: t("No project"),
      options: projects.map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "assigned_to",
      label: t("Assigned To"),
      type: "choice",
      placeholder: t("Unassigned"),
      options: users.map((u) => ({ value: String(u.id), label: u.display_name })),
    },
  ];
  const save = async (values: Values) => {
    const reply = await api.post<{ issue: Issue }>(`${issuesApi}/${issue.id}/edit`, {
      title: values.title,
      description: values.description,
      status: values.status,
      priority: values.priority,
      project_id: values.project_id ? Number(values.project_id) : null,
      assigned_to: values.assigned_to ? Number(values.assigned_to) : null,
    });
    await client.invalidateQueries({ queryKey: ["issues"] });
    toast(t("Issue updated successfully."));
    await navigate(`/issues/${reply.issue.id}`);
  };
  return (
    <>
      <PageHead
        title={t("Edit Issue")}
        sub={issue.title}
        back={{ to: `/issues/${issue.id}`, label: t("Back to Issue") }}
      />
      <Card>
        <Form
          fields={fields}
          values={{
            title: issue.title,
            description: issue.description ?? "",
            status: issue.status,
            priority: issue.priority,
            project_id: issue.project_id ? String(issue.project_id) : "",
            assigned_to: issue.assigned_to ? String(issue.assigned_to) : "",
          }}
          submitLabel={t("Save Changes")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/issues/${issue.id}`)}
          onSubmit={save}
        />
      </Card>
    </>
  );
}
