import { api, Button, Card, DataTable, DateText, Hours, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import { templatesApi, useTemplateAction } from "./parts.tsx";
import type { Template, TemplatePage } from "./types/index.ts";

export default function TemplateList() {
  const applyTemplate = useTemplateAction();
  return (
    <Stack gap="large">
      <PageHead
        title={t("Time Entry Templates")}
        sub={t("Create reusable templates for quick time entries")}
        actions={<LinkButton to="/templates/new" variant="primary">{t("New Template")}</LinkButton>}
      />
      <Card>
        <DataTable<Template>
          id="hourtemplates"
          load={(params) => api.get<TemplatePage>(templatesApi, { ...params, sort: params.sort || "-last_used_at" }) as Promise<Page<Template>>}
          rowLink={(tpl) => `/templates/${tpl.id}`}
          columns={[
            { id: "name", label: t("Name"), sort: true, render: (tpl) => <strong>{tpl.name}</strong> },
            { id: "project", label: t("Project"), render: (tpl) => tpl.project_name ?? <span className="muted">{t("No project")}</span> },
            { id: "task", label: t("Task"), render: (tpl) => tpl.task_name ?? <span className="muted">—</span> },
            { id: "default_duration_minutes", label: t("Default Duration"), sort: true, end: true, render: (tpl) => (tpl.default_duration === null ? <span className="muted">—</span> : <Hours hours={tpl.default_duration} />) },
            { id: "tags", label: t("Tags"), render: (tpl) => tpl.tags ?? <span className="muted">—</span> },
            { id: "usage_count", label: t("Times Used"), sort: true, end: true, render: (tpl) => tpl.usage_count },
            { id: "last_used_at", label: t("Last Used"), sort: true, render: (tpl) => <DateText value={tpl.last_used_at} /> },
            {
              id: "actions",
              label: t("Actions"),
              render: (tpl) => (
                <Button small variant="primary" onClick={() => void applyTemplate(tpl.id)}>
                  {t("Use Template")}
                </Button>
              ),
            },
          ]}
          empty={{
            title: t("No templates yet"),
            text: t("Create your first time entry template to speed up your workflow."),
            action: <LinkButton to="/templates/new" variant="primary">{t("Create Your First Template")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
