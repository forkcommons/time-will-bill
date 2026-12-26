import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, PageHead, Stack, t, useSettings, useToast, type Field, type Option, type Values } from "../../kit";
import { crmApi, currencyOptions, dealsApi, numberOrNull, stageOptions } from "./parts.tsx";
import type { Deal, QuoteChoices } from "./types/index.ts";

export interface ClientChoice {
  id: number;
  name: string;
}

export interface ContactChoice {
  id: number;
  full_name?: string;
  first_name: string;
  last_name: string;
}

export function dealFields(input: {
  clients: Option[];
  contacts?: Option[];
  quotes: Option[];
  office?: string;
  current?: string | null;
}): Field[] {
  const fields: Field[] = [
    { name: "name", label: t("Deal Name"), type: "text", required: true },
    { name: "client_id", label: t("Client"), type: "choice", placeholder: t("Select Client"), options: input.clients },
  ];
  if (input.contacts) {
    fields.push({ name: "contact_id", label: t("Contact"), type: "choice", placeholder: t("Select Contact"), options: input.contacts });
  }
  fields.push(
    { name: "stage", label: t("Stage"), type: "choice", required: true, options: stageOptions() },
    { name: "value", label: t("Deal Value"), type: "number" },
    { name: "currency_code", label: t("Currency"), type: "choice", required: true, options: currencyOptions(input.office, input.current) },
    { name: "probability", label: t("Win Probability (%)"), type: "number", required: true },
    { name: "expected_close_date", label: t("Expected Close Date"), type: "date" },
    { name: "related_quote_id", label: t("Related Quote"), type: "choice", placeholder: t("Select Quote"), options: input.quotes },
    { name: "description", label: t("Description"), type: "textarea" },
    { name: "notes", label: t("Notes"), type: "textarea" },
  );
  return fields;
}

export function dealBody(values: Values): Record<string, unknown> {
  return {
    name: values.name,
    client_id: numberOrNull(values.client_id),
    ...("contact_id" in values ? { contact_id: numberOrNull(values.contact_id) } : {}),
    stage: values.stage,
    value: values.value,
    currency_code: values.currency_code,
    probability: numberOrNull(values.probability) ?? 50,
    expected_close_date: values.expected_close_date || null,
    related_quote_id: numberOrNull(values.related_quote_id),
    description: values.description,
    notes: values.notes,
  };
}

export default function DealCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const clients = useQuery({
    queryKey: ["clients", "options"],
    queryFn: () => api.get<{ clients: ClientChoice[] }>("/api/v1/clients/options"),
  });
  const quotes = useQuery({
    queryKey: ["crm", "options"],
    queryFn: () => api.get<QuoteChoices>(`${crmApi}/options`),
  });
  return (
    <Stack gap="large">
      <PageHead title={t("Create Deal")} sub={t("Manage deal information")} back={{ to: "/deals", label: t("Deals") }} />
      <Card>
        <Form
          fields={dealFields({
            clients: (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
            quotes: (quotes.data?.quotes ?? []).map((q) => ({ value: String(q.id), label: `${q.quote_number} - ${q.title}` })),
            office: settings.currency,
          })}
          values={{ stage: "prospecting", probability: 50, currency_code: settings.currency ?? "EUR" }}
          submitLabel={t("Save Deal")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/deals")}
          onSubmit={async (values) => {
            const reply = await api.post<{ deal: Deal }>(dealsApi, dealBody(values));
            await client.invalidateQueries({ queryKey: ["deals"] });
            toast(t("Deal created successfully"));
            await navigate(`/deals/${reply.deal.id}`);
          }}
        />
      </Card>
    </Stack>
  );
}
