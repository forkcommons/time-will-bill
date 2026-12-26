import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useParams } from "react-router";
import { api, Badge, Card, Data, DateText, EmptyState, ErrorBox, Form, Loading, PageHead, Stack, t, useLive, type Values } from "../../kit";
import { clientsApi } from "./parts.tsx";
import type { ClientDetail, ClientMessage } from "./types/index.ts";

export default function ClientMessages() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const [formKey, setFormKey] = useState(0);
  const detail = useQuery({
    queryKey: ["clients", "one", id],
    queryFn: () => api.get<ClientDetail>(`${clientsApi}/${encodeURIComponent(id)}`),
  });
  const messages = useQuery({
    queryKey: ["clients", "messages", id],
    queryFn: () => api.get<{ messages: ClientMessage[] }>(`${clientsApi}/${encodeURIComponent(id)}/messages`),
    refetchInterval: 5000,
  });
  useLive("client_message.", () => void messages.refetch());

  const send = async (values: Values) => {
    await api.post(`${clientsApi}/${encodeURIComponent(id)}/messages`, { body: String(values.body ?? "") });
    await client.invalidateQueries({ queryKey: ["clients", "messages", id] });
    setFormKey((n) => n + 1);
  };

  if (detail.isPending || messages.isPending) return detail.error || messages.error ? <ErrorBox error={detail.error ?? messages.error} /> : <Loading />;
  if (!detail.data || !messages.data) return <ErrorBox error={detail.error ?? messages.error} />;
  const canEdit = detail.data.client.can_edit;
  const list = messages.data.messages;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Messages")}
        sub={<Data>{detail.data.client.name}</Data>}
        back={{ to: `/clients/${detail.data.client.id}`, label: detail.data.client.name }}
      />
      <ErrorBox error={messages.error} retry={() => void messages.refetch()} />
      <Card title={t("Conversation")}>
        {list.length === 0 && <EmptyState title={t("No messages yet")} text={t("Start the conversation.")} />}
        <Stack gap="small">
          {list.map((message) => (
            <div key={message.id}>
              <div className="row">
                <Badge tone={message.sender_type === "team" ? "info" : "neutral"}>
                  {message.sender_type === "team" ? t("Team") : t("Client")}
                </Badge>
                <span className="muted"><Data>{message.sender_name ?? message.sender_type}</Data> · <DateText value={message.created_at} /></span>
              </div>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{message.body}</p>
            </div>
          ))}
        </Stack>
      </Card>
      {canEdit && (
        <Card title={t("Write a message")}>
          <Form
            key={formKey}
            fields={[{ name: "body", label: t("Message"), type: "textarea", required: true, placeholder: t("Write a message…") }]}
            submitLabel={t("Send")}
            onSubmit={send}
          />
        </Card>
      )}
    </Stack>
  );
}
