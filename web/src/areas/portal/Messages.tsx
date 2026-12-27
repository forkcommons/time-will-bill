import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Card, DateText, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { PortalNav, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { MessagesReply } from "./types/index.ts";

export default function PortalMessages() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["portal", "messages"],
    queryFn: () => api.get<MessagesReply>(`${portalApi}/messages`),
    refetchInterval: 5000,
  });
  useLive("client_message.", () => void query.refetch());
  const send = async (values: Values) => {
    await api.post(`${portalApi}/messages`, { body: values.body });
    await client.invalidateQueries({ queryKey: ["portal", "messages"] });
    await client.invalidateQueries({ queryKey: ["portal", "profile"] });
    toast(t("Message sent."));
  };
  const data = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Messages")}
        sub={t("Talk with your team")}
        back={{ to: "/client-portal", label: t("Dashboard") }}
        actions={data && data.unread_count > 0 ? <Badge tone="info">{t("{count} unread", { count: data.unread_count })}</Badge> : undefined}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      <Card title={t("Conversation")}>
        {data && data.messages.length === 0 && <p className="muted">{t("No messages yet.")}</p>}
        {data && data.messages.length > 0 && (
          <Stack gap="small">
            {data.messages.map((message) => (
              <div key={message.id}>
                <strong data-raw="">{message.sender_name ?? message.sender_type}</strong>
                {" · "}
                <span className="muted">{message.sender_type === "team" ? t("Team") : t("Client")}</span>
                {" · "}
                <DateText value={message.created_at} />
                <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{message.body}</p>
                {message.attachments.length > 0 && (
                  <p className="muted">{t("{count} attachment(s)", { count: message.attachments.length })}</p>
                )}
              </div>
            ))}
          </Stack>
        )}
      </Card>
      <Card title={t("Send a message")}>
        <Form
          fields={[{ name: "body", label: t("Message"), type: "textarea", required: true }]}
          submitLabel={t("Send message")}
          onSubmit={send}
        />
      </Card>
    </Stack>
  );
}
