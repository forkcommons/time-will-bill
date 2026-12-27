import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, Data, ErrorBox, Facts, Form, LinkButton, Loading, PageHead, Row, Stack, t, useToast, type Field, type Values } from "../../kit";
import type { EmailConfig, EmailStatus, MessageReply } from "./types/index.ts";

export default function Email() {
  const client = useQueryClient();
  const toast = useToast();
  const config = useQuery({ queryKey: ["email", "config"], queryFn: () => api.get<EmailConfig>("/api/v1/admin/email/config") });
  const status = useQuery({ queryKey: ["email", "status"], queryFn: () => api.get<EmailStatus>("/api/v1/admin/email/status") });
  const refresh = async () => {
    await Promise.all([client.invalidateQueries({ queryKey: ["email"] }), client.invalidateQueries({ queryKey: ["settings", "mail"] })]);
  };
  const yes = (value: boolean) => <Badge tone={value ? "good" : "neutral"}>{value ? t("Yes") : t("No")}</Badge>;
  const fields = (passwordSet: boolean): Field[] => [
    { name: "enabled", label: t("Send e-mail from this program"), type: "switch" },
    { name: "server", label: t("Mail Server"), type: "text", placeholder: t("smtp.example.com"), help: t("The name of your mail server.") },
    { name: "port", label: t("Mail Port"), type: "number", required: true },
    { name: "use_tls", label: t("Use TLS"), type: "switch" },
    { name: "use_ssl", label: t("Use SSL"), type: "switch", help: t("Choose TLS or SSL, not both.") },
    { name: "username", label: t("Username"), type: "text", autoComplete: "off" },
    { name: "password", label: t("Password"), type: "password", autoComplete: "new-password", placeholder: passwordSet ? t("Leave empty to keep the current password") : "" },
    { name: "default_sender", label: t("Default Sender"), type: "text", placeholder: t("noreply@example.com") },
    { name: "test_recipient", label: t("Test recipient email"), type: "text", placeholder: t("you@example.com") },
  ];
  const configValues = (c: EmailConfig): Values => ({
    enabled: c.enabled,
    server: c.server,
    port: c.port,
    use_tls: c.use_tls,
    use_ssl: c.use_ssl,
    username: c.username,
    password: "",
    default_sender: c.default_sender,
    test_recipient: c.test_recipient,
  });
  return (
    <Stack gap="large">
      <PageHead
        title={t("Email")}
        sub={t("The mail server, its state and a test mail.")}
        actions={<LinkButton to="/settings/email-templates">{t("Email templates")}</LinkButton>}
      />
      <ErrorBox error={config.error ?? status.error} retry={() => { void config.refetch(); void status.refetch(); }} />
      {config.isPending && <Loading />}
      {config.data && (
        <Card
          title={t("Your e-mail provider")}
          actions={
            <Button small onClick={() => { void config.refetch(); void status.refetch(); }}>
              {t("Reset")}
            </Button>
          }
        >
          <Form
            key={config.dataUpdatedAt}
            fields={fields(config.data.password_set)}
            values={configValues(config.data)}
            submitLabel={t("Save Configuration")}
            onSubmit={async (next) => {
              const reply = await api.put<MessageReply>("/api/v1/admin/email/config", next);
              await refresh();
              toast(t(reply.message));
            }}
          />
        </Card>
      )}
      <Card
        title={t("Email Configuration Status")}
        actions={<Button small onClick={() => void status.refetch()}>{t("Refresh")}</Button>}
      >
        {status.data && (
          <Stack>
            <Row>
              <Badge tone={status.data.configured ? "good" : "bad"}>{status.data.configured ? t("Ready to send") : t("Not ready yet")}</Badge>
            </Row>
            {status.data.errors.length > 0 && (
              <div role="alert">
                <h3>{t("Errors")}</h3>
                <ul>{status.data.errors.map((e) => <li key={e}><Data>{e}</Data></li>)}</ul>
              </div>
            )}
            {status.data.warnings.length > 0 && (
              <div>
                <h3>{t("Warnings")}</h3>
                <ul>{status.data.warnings.map((w) => <li key={w}><Data>{w}</Data></li>)}</ul>
              </div>
            )}
            <Facts
              items={[
                [t("Mail Server"), <Data>{status.data.settings.server}</Data>],
                [t("Mail Port"), <Data>{status.data.settings.port}</Data>],
                [t("Username"), <Data>{status.data.settings.username}</Data>],
                [t("Password set"), yes(status.data.settings.password_set)],
                [t("Use TLS"), yes(status.data.settings.use_tls)],
                [t("Use SSL"), yes(status.data.settings.use_ssl)],
                [t("Default Sender"), <Data>{status.data.settings.default_sender}</Data>],
              ]}
            />
          </Stack>
        )}
      </Card>
      <Card title={t("Send Test Email")}>
        <Form
          key={config.data?.test_recipient ?? ""}
          fields={[
            { name: "recipient", label: t("Recipient"), type: "text", required: true, placeholder: t("you@example.com") },
          ]}
          values={{ recipient: config.data?.test_recipient ?? "" }}
          submitLabel={t("Send Test Email")}
          onSubmit={async (values) => {
            const reply = await api.post<MessageReply>("/api/v1/admin/email/test", { recipient: values.recipient });
            toast(t(reply.message));
          }}
        />
      </Card>
    </Stack>
  );
}
