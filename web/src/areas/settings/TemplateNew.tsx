import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";

function templateFields(forCreate: boolean): Field[] {
  return [
    { name: "name", label: t("Template Name"), type: "text", required: true, help: t("A unique name to identify this template.") },
    { name: "description", label: t("Description"), type: "text", help: t("Optional description of this template.") },
    { name: "is_default", label: t("Set as default template"), type: "switch" },
    {
      name: "html", label: t("HTML Template"), type: "textarea", required: forCreate,
      help: t("Use variables like {{ invoice.client_name }}, {{ invoice.total_amount }}, {{ company_name }} and {{ custom_message }}."),
    },
    { name: "css", label: t("CSS Styles (Optional)"), type: "textarea", help: t("CSS styles for the email template. It is wrapped in a style tag.") },
  ];
}

export default function TemplateNew() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  return (
    <Stack gap="large">
      <PageHead title={t("Create Email Template")} back={{ to: "/settings/email-templates", label: t("Email Templates") }} />
      <Card>
        <Form
          fields={templateFields(true)}
          values={{ name: "", description: "", is_default: false, html: "", css: "" }}
          submitLabel={t("Create Template")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/settings/email-templates")}
          onSubmit={async (values: Values) => {
            const reply = await api.post<{ email_template: { id: number } }>("/api/v1/email-templates", values);
            await client.invalidateQueries({ queryKey: ["email-templates"] });
            toast(t("Email template created successfully"));
            await navigate(`/settings/email-templates/${reply.email_template.id}`);
          }}
        />
      </Card>
    </Stack>
  );
}
