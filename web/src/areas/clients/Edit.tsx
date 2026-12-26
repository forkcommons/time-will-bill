import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type CSSProperties } from "react";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, ErrorBox, Facts, Form, Hours, LinkButton, Loading, Money, Num, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { clientBody, clientFields, clientValues, reminderPolicyOptions } from "./fields.ts";
import { clientsApi } from "./parts.tsx";
import type { ClientDetail, ReminderPoliciesReply } from "./types/index.ts";

export default function ClientEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const toast = useToast();
  const [sending, setSending] = useState(false);
  const detail = useQuery({
    queryKey: ["clients", "one", id],
    queryFn: () => api.get<ClientDetail>(`${clientsApi}/${encodeURIComponent(id)}`),
  });
  const policies = useQuery({
    queryKey: ["clients", "reminder-policies"],
    queryFn: () => api.get<ReminderPoliciesReply>(`${clientsApi}/reminder-policies`),
  });
  if (detail.isPending || policies.isPending) return detail.error || policies.error ? <ErrorBox error={detail.error ?? policies.error} /> : <Loading />;
  if (!detail.data || !policies.data) return <ErrorBox error={detail.error ?? policies.error} />;
  const data = detail.data;
  const client = data.client;
  const save = async (values: Values) => {
    const reply = await api.put<{ client: ClientDetail["client"]; cascaded_projects: number }>(`${clientsApi}/${client.id}`, clientBody(values));
    await queryClient.invalidateQueries({ queryKey: ["clients"] });
    toast(reply.cascaded_projects > 0
      ? t("{count} project(s) were set to non-billable.", { count: reply.cascaded_projects })
      : t("Client updated successfully"));
    await navigate(`/clients/${client.id}`);
  };
  const sendEmail = async () => {
    setSending(true);
    try {
      await api.post(`${clientsApi}/${client.id}/send-portal-password-email`, {});
      toast(t("Password setup email sent successfully to {email}", { email: client.email ?? "" }));
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    } finally {
      setSending(false);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Client")}
        raw={false}
        sub={<span data-raw="">{client.name}</span>}
        back={{ to: `/clients/${client.id}`, label: t("Back to Client") }}
      />
      <div className="grid" style={{ "--min": "20rem" } as CSSProperties}>
        <Card>
          <Form
            fields={clientFields(data.custom_field_definitions, true, reminderPolicyOptions(policies.data.reminder_policies))}
            values={clientValues(data)}
            submitLabel={t("Update Client")}
            onCancel={() => void navigate(`/clients/${client.id}`)}
            onSubmit={save}
          />
          {client.portal_enabled && client.portal_username && client.email && (
            <Stack>
              <hr />
              <p className="muted">{t("Send an email to {email} with a link to set their portal password.", { email: client.email })}</p>
              <div>
                <Button onClick={() => void sendEmail()} disabled={sending}>{t("Send Password Setup Email")}</Button>
              </div>
            </Stack>
          )}
          {client.portal_enabled && client.portal_username && !client.email && (
            <p className="muted">{t("Email address is required to send password setup email. Please set the client email address above.")}</p>
          )}
        </Card>
        <Card title={t("Client Statistics")}>
          <Facts
            items={[
              [t("Total Projects"), <Num value={client.total_projects} />],
              [t("Active Projects"), <Num value={client.active_projects} />],
              [t("Total Hours"), <Hours hours={client.total_hours} />],
              [t("Est. Total Cost"), <Money value={client.estimated_total_cost} />],
            ]}
          />
          <p><LinkButton to={`/clients/${client.id}`} small>{t("Back to Client")}</LinkButton></p>
        </Card>
      </div>
    </Stack>
  );
}
