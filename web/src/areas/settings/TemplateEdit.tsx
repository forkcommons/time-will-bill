import { useState } from "react";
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

/** The mail template as safe HTML for the preview: no scripts, no frames, no event handlers. */
export function safePreview(html: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll("script, iframe, object, embed, link, meta, base, form").forEach((node) => node.remove());
  for (const el of Array.from(doc.body.querySelectorAll("*"))) {
    for (const attr of Array.from(el.attributes)) {
      const name = attr.name.toLowerCase();
      const value = attr.value.trim().toLowerCase().replace(/[\u0000-\u0020]/g, "");
      if (name.startsWith("on")) {
        el.removeAttribute(attr.name);
      } else if ((name === "href" || name === "src" || name === "action") && (value.startsWith("javascript:") || value.startsWith("data:text/html"))) {
        el.removeAttribute(attr.name);
      }
    }
  }
  return doc.body.innerHTML;
}

function TemplateForm({ template }: { template: EmailTemplate }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [html, setHtml] = useState(template.html ?? "");
  const values: Values = {
    name: template.name,
    description: template.description ?? "",
    is_default: template.is_default,
    html: template.html ?? "",
    css: template.css ?? "",
  };
  const preview = safePreview(html);
  return (
    <Stack gap="large">
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={t("Update Template")}
          cancelLabel={t("Cancel")}
          onChange={(next) => setHtml(String(next.html ?? ""))}
          onCancel={() => void navigate(`/settings/email-templates/${template.id}`)}
          onSubmit={async (next) => {
            await api.put(`/api/v1/email-templates/${template.id}`, next);
            await client.invalidateQueries({ queryKey: ["email-templates"] });
            toast(t("Email template updated successfully"));
            await navigate(`/settings/email-templates/${template.id}`);
          }}
        />
      </Card>
      <Card title={t("Live preview")}>
        {preview.trim() ? (
          <div className="mail-preview" data-raw="" data-testid="template-preview" dangerouslySetInnerHTML={{ __html: preview }} />
        ) : (
          <p className="muted">{t("Type the template text to see it here.")}</p>
        )}
      </Card>
    </Stack>
  );
}

export default function TemplateEdit() {
  const { id } = useParams();
  const q = useQuery({
    queryKey: ["email-templates", id],
    queryFn: () => api.get<{ email_template: EmailTemplate }>(`/api/v1/email-templates/${id}`),
  });
  if (q.isPending) return <Loading />;
  if (q.error || !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  const template = q.data.email_template;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Email Template")}
        sub={<span data-raw="">{template.name}</span>}
        back={{ to: `/settings/email-templates/${template.id}`, label: t("Email Template") }}
      />
      <TemplateForm template={template} />
    </Stack>
  );
}
