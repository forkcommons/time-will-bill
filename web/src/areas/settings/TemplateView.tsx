import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Badge, Button, Card, ConfirmDelete, DateText, ErrorBox, Facts, Form, LinkButton, Loading, PageHead, Stack, t, useToast } from "../../kit";
import type { EmailTemplate, MessageReply } from "./types/index.ts";

export default function TemplateView() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const q = useQuery({
    queryKey: ["email-templates", id],
    queryFn: () => api.get<{ email_template: EmailTemplate }>(`/api/v1/email-templates/${id}`),
  });
  if (q.isPending) return <Loading />;
  if (q.error || !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  const template = q.data.email_template;
  const remove = async () => {
    await api.del(`/api/v1/email-templates/${template.id}`);
    await client.invalidateQueries({ queryKey: ["email-templates"] });
    toast(t("Email template deleted successfully"));
    await navigate("/settings/email-templates");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={template.name}
        raw
        sub={t("Email template details")}
        back={{ to: "/settings/email-templates", label: t("Email Templates") }}
        actions={
          <>
            <LinkButton to={`/settings/email-templates/${template.id}/edit`} variant="primary">{t("Edit")}</LinkButton>
            <Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>
          </>
        }
      />
      <Card title={t("Send test email")}>
        <Stack>
          <p className="muted">{t("Sends the saved template the same way as a real invoice email. The default address is under Email settings.")}</p>
          <Form
            fields={[
              { name: "recipient", label: t("Recipient"), type: "text", placeholder: t("user@example.com") },
              { name: "invoice_id", label: t("Invoice ID (optional)"), type: "number" },
              { name: "custom_message", label: t("Custom Message"), type: "textarea" },
            ]}
            values={{ recipient: "", invoice_id: "", custom_message: "" }}
            submitLabel={t("Send test email")}
            onSubmit={async (values) => {
              const reply = await api.post<MessageReply>(`/api/v1/email-templates/${template.id}/send-test`, values);
              toast(t(reply.message));
            }}
          />
        </Stack>
      </Card>
      <Card title={t("Template Information")}>
        <Facts
          items={[
            [t("Name"), <span data-raw="">{template.name}</span>],
            ...(template.description ? [[t("Description"), <span data-raw="">{template.description}</span>] as [string, ReactNode]] : []),
            [t("Status"), <Badge tone={template.is_default ? "good" : "neutral"}>{template.is_default ? t("Default") : t("Active")}</Badge>],
            [t("Created"), <DateText value={template.created_at} />],
            [t("Last Updated"), <DateText value={template.updated_at} />],
          ]}
        />
      </Card>
      {template.html && (
        <Card title={t("HTML Template")}>
          <pre data-raw="" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", margin: 0 }}>{template.html}</pre>
        </Card>
      )}
      {template.css && (
        <Card title={t("CSS Styles")}>
          <pre data-raw="" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", margin: 0 }}>{template.css}</pre>
        </Card>
      )}
      <ConfirmDelete
        open={asking}
        title={t("Delete Email Template")}
        lost={t("The text of this email template is lost. This cannot be undone.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
