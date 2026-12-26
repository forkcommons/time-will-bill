import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values,
} from "../../kit";
import { httpMethods, webhooksApi } from "./parts.tsx";
import type { EventsReply, Webhook, WebhookCreated } from "./types/index.ts";

export default function WebhookForm() {
  const { id } = useParams();
  const editing = id !== undefined;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const events = useQuery({
    queryKey: ["webhook-events"],
    queryFn: () => api.get<EventsReply>(`${webhooksApi}/events`),
  });
  const hook = useQuery({
    queryKey: ["webhooks", id],
    queryFn: () => api.get<{ webhook: Webhook }>(`${webhooksApi}/${id}`),
    enabled: editing,
  });

  const save = async (values: Values) => {
    const payload = {
      name: String(values.name ?? "").trim(),
      description: values.description ? String(values.description).trim() : null,
      url: String(values.url ?? "").trim(),
      events: (values.events as string[] | undefined) ?? [],
      http_method: String(values.http_method ?? "POST"),
      content_type: String(values.content_type ?? "application/json").trim(),
      is_active: Boolean(values.is_active),
      max_retries: Number(values.max_retries),
      retry_delay_seconds: Number(values.retry_delay_seconds),
      timeout_seconds: Number(values.timeout_seconds),
    };
    if (editing) {
      await api.patch(`${webhooksApi}/${id}`, {
        ...payload,
        regenerate_secret: Boolean(values.regenerate_secret),
      });
      await Promise.all([
        client.invalidateQueries({ queryKey: ["webhooks"] }),
        client.invalidateQueries({ queryKey: ["webhooks", id] }),
      ]);
      toast(t("Webhook updated successfully"));
      await navigate(`/admin/webhooks/${id}`);
    } else {
      const reply = await api.post<WebhookCreated>(webhooksApi, payload);
      await client.invalidateQueries({ queryKey: ["webhooks"] });
      toast(t("Webhook created successfully"));
      await navigate(`/admin/webhooks/${reply.webhook.id}`);
    }
  };

  const problem = events.error ?? hook.error;
  const ready = events.data && (!editing || hook.data);
  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Webhook") : t("Create Webhook")}
        sub={t("Configure webhook for integrations")}
        back={{ to: "/admin/webhooks", label: t("Webhooks") }}
      />
      <Card>
        <ErrorBox error={problem} retry={() => { void events.refetch(); if (editing) void hook.refetch(); }} />
        {!ready && !problem && <Loading />}
        {ready && (
          <Form
            values={editing && hook.data
              ? {
                name: hook.data.webhook.name,
                description: hook.data.webhook.description ?? "",
                url: hook.data.webhook.url,
                events: hook.data.webhook.events,
                http_method: hook.data.webhook.http_method,
                content_type: hook.data.webhook.content_type,
                max_retries: hook.data.webhook.max_retries,
                retry_delay_seconds: hook.data.webhook.retry_delay_seconds,
                timeout_seconds: hook.data.webhook.timeout_seconds,
                is_active: hook.data.webhook.is_active,
                regenerate_secret: false,
              }
              : {
                name: "",
                description: "",
                url: "",
                events: [],
                http_method: "POST",
                content_type: "application/json",
                max_retries: 3,
                retry_delay_seconds: 60,
                timeout_seconds: 30,
                is_active: true,
              }}
            fields={[
              { name: "name", label: t("Name"), type: "text", required: true, autoComplete: "off" },
              { name: "description", label: t("Description"), type: "textarea" },
              {
                name: "url",
                label: t("Webhook URL"),
                type: "text",
                required: true,
                autoComplete: "off",
                help: t("The URL where webhook events will be sent"),
              },
              {
                name: "events",
                label: t("Events"),
                type: "multi",
                required: true,
                options: events.data.events.map((event) => ({ value: event, label: event })),
                help: t("Select which events should trigger this webhook"),
              },
              {
                name: "http_method",
                label: t("HTTP Method"),
                type: "choice",
                required: true,
                options: httpMethods.map((method) => ({ value: method, label: method })),
              },
              {
                name: "content_type",
                label: t("Content Type"),
                type: "text",
                required: true,
                help: t("Usually application/json"),
              },
              {
                name: "max_retries",
                label: t("Max Retries"),
                type: "number",
                required: true,
                help: t("A number from 0 to 10"),
              },
              {
                name: "retry_delay_seconds",
                label: t("Retry Delay (seconds)"),
                type: "number",
                required: true,
              },
              {
                name: "timeout_seconds",
                label: t("Timeout (seconds)"),
                type: "number",
                required: true,
              },
              { name: "is_active", label: t("Active"), type: "switch" },
              ...(editing
                ? [{
                  name: "regenerate_secret",
                  label: t("Regenerate Secret"),
                  type: "switch" as const,
                  help: t("Warning: Regenerating the secret will invalidate the current secret"),
                }]
                : []),
            ]}
            submitLabel={t("Save")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/admin/webhooks")}
            onSubmit={save}
          />
        )}
      </Card>
    </Stack>
  );
}
