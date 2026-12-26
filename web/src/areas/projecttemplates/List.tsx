import { useQuery } from "@tanstack/react-query";
import {
  api, Badge, Card, DataTable, DateText, LinkButton, Num, PageHead, Stack, t, useMe, type Page,
} from "../../kit";
import { TagList, templatesApi } from "./parts.tsx";
import type { Template } from "./types/index.ts";

export default function TemplateList() {
  const me = useMe();
  const meta = useQuery({
    queryKey: ["projecttemplates", "meta"],
    queryFn: () => api.get<{ categories: string[] }>(templatesApi, { per_page: 1 }),
  });
  const categories = meta.data?.categories ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Project Templates")}
        sub={t("Create reusable project configurations")}
        actions={<LinkButton to="/project-templates/new" variant="primary">{t("Create Template")}</LinkButton>}
      />
      <Card>
        <DataTable<Template>
          id="project-templates"
          load={(params) => api.get<Page<Template>>(templatesApi, params)}
          filters={[
            { name: "category", label: t("Category"), options: categories.map((c) => ({ value: c, label: c })) },
            { name: "public", label: t("Visibility"), options: [{ value: "true", label: t("Public templates") }] },
          ]}
          columns={[
            { id: "name", label: t("Name"), sort: true, render: (row) => <span data-raw="">{row.name}</span> },
            { id: "category", label: t("Category"), sort: true, render: (row) => row.category ? <span data-raw="">{row.category}</span> : "—" },
            { id: "tags", label: t("Tags"), render: (row) => <TagList tags={row.tags} /> },
            {
              id: "is_public",
              label: t("Visibility"),
              render: (row) => <Badge tone={row.is_public ? "good" : "neutral"}>{row.is_public ? t("Public") : t("Private")}</Badge>,
            },
            { id: "usage_count", label: t("Uses"), sort: true, end: true, render: (row) => <Num value={row.usage_count} /> },
            { id: "last_used_at", label: t("Last Used"), render: (row) => <DateText value={row.last_used_at} /> },
            {
              id: "actions",
              label: t("Actions"),
              render: (row) => (
                <span className="row">
                  {row.created_by === me.user.id && <LinkButton to={`/project-templates/${row.id}/edit`} small>{t("Edit")}</LinkButton>}
                  <LinkButton to={`/project-templates/${row.id}/create-project`} small>{t("Create Project")}</LinkButton>
                </span>
              ),
            },
          ]}
          rowLink={(row) => `/project-templates/${row.id}`}
          empty={{
            title: t("No templates found"),
            text: t("Create your first project template to quickly set up new projects with pre-configured settings and tasks."),
            action: <LinkButton to="/project-templates/new" variant="primary">{t("Create Template")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
