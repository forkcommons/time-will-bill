import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, ErrorBox, Facts, Form, Loading, Money, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { quotesApi, StatusBadge } from "./parts.tsx";
import type { Quote } from "./types/index.ts";

export default function QuoteAccept() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["quotes", "one", id],
    queryFn: () => api.get<{ quote: Quote }>(`${quotesApi}/${encodeURIComponent(id)}`),
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const quote = query.data.quote;

  const accept = async (values: Values) => {
    const name = String(values.project_name ?? "").trim();
    const reply = await api.post<{ project_id: number; quote: Quote }>(`${quotesApi}/${quote.id}/accept`, {
      project_name: name || null,
    });
    await client.invalidateQueries({ queryKey: ["quotes"] });
    toast(t("Quote accepted and project created successfully"));
    await navigate(`/projects/${reply.project_id}`);
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Accept Quote")} sub={<span data-raw="">{quote.quote_number}</span>} back={{ to: `/quotes/${quote.id}`, label: t("Quote Details") }} />
      <Card title={t("Quote Details")}>
        <Facts
          items={[
            [t("Title"), <span key="title" data-raw="">{quote.title}</span>],
            [t("Client"), <span key="client" data-raw="">{quote.client_name}</span>],
            [t("Status"), <StatusBadge key="status" status={quote.status} />],
            [t("Total Amount"), <Money key="total" value={quote.total_amount} currency={quote.currency_code} />],
          ]}
        />
      </Card>
      {quote.can_be_accepted ? (
        <Card title={t("Create Project")}>
          <Stack>
            <p className="muted">{t("Accepting this quote will create a new project with the budget from the quote.")}</p>
            <Form
              fields={[{ name: "project_name", label: t("Project Name"), type: "text", required: true, help: t("The project will be created with the budget from the quote") }]}
              values={{ project_name: quote.title }}
              submitLabel={t("Accept Quote & Create Project")}
              cancelLabel={t("Cancel")}
              onCancel={() => void navigate(`/quotes/${quote.id}`)}
              onSubmit={accept}
            />
          </Stack>
        </Card>
      ) : (
        <Card title={t("Cannot accept")}>
          <p>{t("This quote cannot be accepted")}</p>
        </Card>
      )}
    </Stack>
  );
}
