import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useSettings, useToast } from "../../kit";
import { dealBody, dealFields, type ClientChoice, type ContactChoice } from "./DealCreate.tsx";
import { crmApi, dealsApi } from "./parts.tsx";
import type { Deal, QuoteChoices } from "./types/index.ts";

export default function DealEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const query = useQuery({
    queryKey: ["deals", "one", id],
    queryFn: () => api.get<{ deal: Deal }>(`${dealsApi}/${encodeURIComponent(id)}`),
  });
  const clients = useQuery({
    queryKey: ["clients", "options"],
    queryFn: () => api.get<{ clients: ClientChoice[] }>("/api/v1/clients/options"),
  });
  const quotes = useQuery({
    queryKey: ["crm", "options"],
    queryFn: () => api.get<QuoteChoices>(`${crmApi}/options`),
  });
  const contacts = useQuery({
    queryKey: ["deals", "contacts", id],
    queryFn: () => api.get<{ contacts: ContactChoice[] }>(`/api/deals/${encodeURIComponent(id)}/contacts`),
  });
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <Loading />;
  const deal = query.data.deal;
  const contactOptions = (contacts.data?.contacts ?? []).map((c) => ({
    value: String(c.id),
    label: `${c.first_name} ${c.last_name}`.trim(),
  }));
  return (
    <Stack gap="large">
      <PageHead title={t("Edit Deal")} sub={deal.name} back={{ to: `/deals/${deal.id}`, label: t("Deals") }} />
      <Card>
        <Form
          fields={dealFields({
            clients: (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
            contacts: contactOptions,
            quotes: (quotes.data?.quotes ?? []).map((q) => ({ value: String(q.id), label: `${q.quote_number} - ${q.title}` })),
            office: settings.currency,
            current: deal.currency_code,
          })}
          values={{
            name: deal.name,
            client_id: deal.client_id === null ? "" : String(deal.client_id),
            contact_id: deal.contact_id === null ? "" : String(deal.contact_id),
            stage: deal.stage,
            value: deal.value,
            currency_code: deal.currency_code,
            probability: deal.probability ?? 50,
            expected_close_date: deal.expected_close_date,
            related_quote_id: deal.related_quote_id === null ? "" : String(deal.related_quote_id),
            description: deal.description,
            notes: deal.notes,
          }}
          submitLabel={t("Save Deal")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/deals/${deal.id}`)}
          onSubmit={async (values) => {
            await api.put(`${dealsApi}/${deal.id}`, dealBody(values));
            await client.invalidateQueries({ queryKey: ["deals"] });
            toast(t("Deal updated successfully"));
            await navigate(`/deals/${deal.id}`);
          }}
        />
      </Card>
    </Stack>
  );
}
