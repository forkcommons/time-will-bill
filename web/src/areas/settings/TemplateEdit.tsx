import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";
import type { EmailTemplate } from "./types/index.ts";

const fields: Field[] = [
  { name: "name", label: t("Template Name"), type: "text", required: true },
  { name: "description", label: t("Description"), type: "text" },
  { name: "is_default", label: t("Set as default template"), type: "switch" },
  {
    name: "html", label: t("HTML Template"), type: "textarea",
    help: t("Use variables like {{ invoice.client_name }}, {{ invoice.total_amount }}, {{ company_name }} and {{ custom_message }}."),
  },
  { name: "css", label: t("CSS Styles (Optional)"), type: "textarea", help: t("CSS styles for the email template. It is wrapped in a style tag.") },
];

export default function TemplateEdit() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({
    queryKey: ["email-templates", id],
    queryFn: () => api.get<{ email_template: EmailTemplate }>(`/api/v1/email-templates/${id}`),
  });
  if (q.isPending) return <Loading />;
  if (q.error || !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  const template = q.data.email_template;
  const values: Values = {
    name: template.name,
    description: template.description ?? "",
    is_default: template.is_default,
    html: template.html ?? "",
    css: template.css ?? "",
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Email Template")}
        sub={<span data-raw="">{template.name}</span>}
        back={{ to: `/settings/email-templates/${template.id}`, label: t("Email Template") }}
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={t("Update Template")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/settings/email-templates/${template.id}`)}
          onSubmit={async (next) => {
            await api.put(`/api/v1/email-templates/${template.id}`, next);
            await client.invalidateQueries({ queryKey: ["email-templates"] });
            toast(t("Email template updated successfully"));
            await navigate(`/settings/email-templates/${template.id}`);
          }}
        />
      </Card>
    </Stack>
  );
}
