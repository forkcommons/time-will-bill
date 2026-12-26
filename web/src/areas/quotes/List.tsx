import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api, Card, DataTable, DateText, Grid, LinkButton, Money, PageHead, Row, Stack, StatTile, t, useLive, useToast,
  type Page, type Params,
} from "../../kit";
import { quotesApi, StatusBadge, statusNames } from "./parts.tsx";
import type { Quote, QuoteAnalytics, QuoteStatus } from "./types/index.ts";

type Answer = Page<Quote> & { analytics?: QuoteAnalytics };
type Bulk = { success_count: number; error_count: number; message: string };

export default function QuoteList() {
  const client = useQueryClient();
  const toast = useToast();
  const [analytics, setAnalytics] = useState<QuoteAnalytics | null>(null);
  useLive("quote.", () => void client.invalidateQueries({ queryKey: ["quotes"] }));

  const load = async (params: Params) => {
    const answer = await api.get<Answer>(quotesApi, { ...params, analytics: "true" });
    setAnalytics(answer.analytics ?? null);
    return answer;
  };
  const bulk = (action: string) => async (ids: (string | number)[]) => {
    const reply = await api.post<Bulk>(`${quotesApi}/bulk-action`, { action, quote_ids: ids });
    toast(reply.message);
    if (reply.error_count > 0) toast(t("{count} could not be changed", { count: reply.error_count }), { tone: "bad" });
    await client.invalidateQueries({ queryKey: ["quotes"] });
    return reply;
  };
  const clients = useQuery({
    queryKey: ["quotes", "clients"],
    queryFn: () => api.get<{ clients: { id: number; name: string }[] }>("/api/v1/clients/options"),
  });
  const statuses = statusNames();
  const statusOptions = (Object.keys(statuses) as QuoteStatus[]).map((value) => ({ value, label: statuses[value] }));
  const clientOptions = (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name }));

  return (
    <Stack gap="large">
      <PageHead
        title={t("Quotes")}
        sub={t("Manage client quotes")}
        actions={
          <Row>
            <LinkButton to="/quotes/templates">{t("Quote Templates")}</LinkButton>
            <LinkButton to="/quotes/new" variant="primary">{t("Create Quote")}</LinkButton>
          </Row>
        }
      />
      {analytics && (
        <>
          <Grid min={11}>
            <StatTile label={t("Total Quotes")} value={analytics.total_quotes} />
            <StatTile label={t("Total Value")} value={<Money value={analytics.total_value} />} />
            <StatTile label={t("Acceptance Rate")} value={<span data-fmt="">{analytics.acceptance_rate}%</span>} />
            <StatTile label={t("Avg Quote Value")} value={<Money value={analytics.avg_value} />} />
          </Grid>
          <Grid min={18}>
            <Card title={t("Quotes by Status")}>
              <Stack gap="small">
                {(Object.keys(statuses) as QuoteStatus[]).map((status) => (
                  <Row key={status} between>
                    <span>{statuses[status]}</span>
                    <strong>{analytics.quotes_by_status[status]}</strong>
                  </Row>
                ))}
              </Stack>
            </Card>
            <Card title={t("Top Clients by Quotes")}>
              <Stack gap="small">
                {analytics.quotes_by_client.length === 0 && <p className="muted">{t("No quotes yet.")}</p>}
                {analytics.quotes_by_client.map((row) => (
                  <Row key={row.name} between>
                    <span data-raw="">{row.name}</span>
                    <span>
                      {row.count} <Money value={row.total} />
                    </span>
                  </Row>
                ))}
              </Stack>
            </Card>
          </Grid>
        </>
      )}
      <DataTable<Quote>
        id="quotes"
        load={load}
        rowLink={(quote) => `/quotes/${quote.id}`}
        filters={[
          { name: "status", label: t("Status"), options: statusOptions },
          { name: "client_id", label: t("Client"), options: clientOptions },
        ]}
        columns={[
          { id: "quote_number", label: t("Quote Number"), sort: true, render: (q) => <span data-raw="">{q.quote_number}</span> },
          { id: "title", label: t("Title"), sort: true, render: (q) => <span data-raw="">{q.title}</span> },
          { id: "client_name", label: t("Client"), sort: true, render: (q) => <span data-raw="">{q.client_name}</span> },
          { id: "total_amount", label: t("Amount"), sort: true, end: true, render: (q) => <Money value={q.total_amount} currency={q.currency_code} /> },
          { id: "status", label: t("Status"), sort: true, render: (q) => <StatusBadge status={q.status} /> },
          { id: "valid_until", label: t("Valid Until"), sort: true, render: (q) => <DateText value={q.valid_until} /> },
          { id: "created_at", label: t("Created"), sort: true, render: (q) => <DateText value={q.created_at} /> },
        ]}
        actions={[
          { label: t("Duplicate"), run: bulk("duplicate") },
          { label: t("Mark as Sent"), run: bulk("mark_sent") },
          { label: t("Delete"), run: bulk("delete"), confirm: t("The chosen quotes are removed with their lines. This cannot be undone.") },
        ]}
        empty={{
          title: t("No quotes yet"),
          text: t("Quotes help you manage client proposals and track acceptance rates."),
          action: <LinkButton to="/quotes/new" variant="primary">{t("Create Your First Quote")}</LinkButton>,
        }}
      />
    </Stack>
  );
}
