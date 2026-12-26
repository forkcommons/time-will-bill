import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { IssueReply, ProjectsReply } from "./types/index.ts";

export default function PortalNewIssue() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const projects = useQuery({ queryKey: ["portal", "projects"], queryFn: () => api.get<ProjectsReply>(`${portalApi}/projects`) });
  const submit = async (values: Values) => {
    const created = await api.post<IssueReply>(`${portalApi}/issues`, {
      title: values.title,
      description: values.description || null,
      project_id: values.project_id ? Number(values.project_id) : null,
      priority: values.priority || "medium",
      submitter_name: values.submitter_name || null,
      submitter_email: values.submitter_email || null,
    });
    await client.invalidateQueries({ queryKey: ["portal", "issues"] });
    toast(t("Issue reported successfully. We will review it shortly."));
    await navigate(`/client-portal/issues/${created.issue.id}`);
  };
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Report New Issue")}
        sub={t("Report a bug or issue you have encountered")}
        back={{ to: "/client-portal/issues", label: t("Issues") }}
      />
      <Card>
        <Form
          fields={[
            { name: "title", label: t("Title"), type: "text", required: true, placeholder: t("Brief description of the issue"), maxLength: 200 },
            { name: "description", label: t("Description"), type: "textarea", placeholder: t("Detailed description of the issue, steps to reproduce, etc.") },
            {
              name: "project_id",
              label: t("Project"),
              type: "choice",
              placeholder: t("Select a project (optional)"),
              options: (projects.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name })),
            },
            {
              name: "priority",
              label: t("Priority"),
              type: "choice",
              options: [
                { value: "low", label: t("Low") },
                { value: "medium", label: t("Medium") },
                { value: "high", label: t("High") },
                { value: "urgent", label: t("Urgent") },
              ],
            },
            { name: "submitter_name", label: t("Your Name"), type: "text", placeholder: t("Your name (optional)"), maxLength: 200 },
            { name: "submitter_email", label: t("Your Email"), type: "text", placeholder: t("Your email (optional)"), maxLength: 200 },
          ]}
          values={{ priority: "medium" }}
          submitLabel={t("Submit Issue")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/client-portal/issues")}
          onSubmit={submit}
        />
      </Card>
    </Stack>
  );
}
