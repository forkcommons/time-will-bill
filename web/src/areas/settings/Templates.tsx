import { api, Badge, Card, DataTable, DateText, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import type { EmailTemplate } from "./types/index.ts";

export default function Templates() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Email Templates")}
        sub={t("Manage email templates for invoice emails.")}
        actions={<LinkButton to="/settings/email-templates/new" variant="primary">{t("Create Email Template")}</LinkButton>}
      />
      <Card>
        <DataTable<EmailTemplate>
          id="email-templates"
          load={(params) => api.get<Page<EmailTemplate>>("/api/v1/email-templates", params)}
          rowLink={(template) => `/settings/email-templates/${template.id}`}
          columns={[
            { id: "name", label: t("Name"), sort: true, render: (template) => <span data-raw="">{template.name}</span> },
            { id: "description", label: t("Description"), render: (template) => <span data-raw="">{template.description ?? "—"}</span> },
            {
              id: "is_default", label: t("Status"), sort: true,
              render: (template) => <Badge tone={template.is_default ? "good" : "neutral"}>{template.is_default ? t("Default") : t("Active")}</Badge>,
            },
            { id: "created_at", label: t("Created"), sort: true, render: (template) => <DateText value={template.created_at} /> },
          ]}
          empty={{
            title: t("No Email Templates Yet"),
            text: t("Create templates to customize invoice and notification emails."),
            action: <LinkButton to="/settings/email-templates/new" variant="primary">{t("Create Email Template")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
