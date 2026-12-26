import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useToast } from "../../kit";
import { useTemplate } from "./parts.tsx";
import type { Project } from "../projects/types/index.ts";

export default function CreateProjectFromTemplate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const template = useTemplate();
  const clients = useQuery({
    queryKey: ["projects", "clients"],
    queryFn: () => api.get<{ clients: { id: number; name: string }[] }>("/api/v1/projects/clients"),
  });
  if (template.isPending || clients.isPending) return <Loading />;
  if (template.error) return <ErrorBox error={template.error} retry={() => void template.refetch()} />;
  if (!template.data) return <ErrorBox error={t("This was not found. It may have been deleted, or you may not see it.")} />;
  const item = template.data.project_template;

  const create = async (values: Record<string, unknown>) => {
    const reply = await api.post<{ project: Project }>(`/api/v1/project-templates/${item.id}/create-project`, {
      client_id: Number(values.client_id),
      name: values.name || null,
      hourly_rate: values.hourly_rate || null,
      billing_ref: values.billing_ref || null,
      code: values.code || null,
    });
    await client.invalidateQueries({ queryKey: ["projects"] });
    await client.invalidateQueries({ queryKey: ["projecttemplates"] });
    toast(t("Project created from template successfully."));
    await navigate(`/projects/${reply.project.id}`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Create Project from Template")}
        sub={<span data-raw="">{item.name}</span>}
        back={{ to: `/project-templates/${item.id}`, label: t("Project Template") }}
        actions={<LinkButton to={`/project-templates/${item.id}`} small>{t("Project Template")}</LinkButton>}
      />
      <Card>
        <Form
          fields={[
            {
              name: "client_id",
              label: t("Client"),
              type: "choice",
              required: true,
              options: (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
            },
            { name: "name", label: t("Project Name"), type: "text", maxLength: 200, placeholder: item.name },
            { name: "hourly_rate", label: t("Hourly Rate"), type: "money" },
            { name: "billing_ref", label: t("Billing Reference"), type: "text", maxLength: 100 },
            { name: "code", label: t("Project Code"), type: "text", maxLength: 20 },
          ]}
          submitLabel={t("Create Project")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/project-templates/${item.id}`)}
          onSubmit={create}
        />
      </Card>
    </Stack>
  );
}
