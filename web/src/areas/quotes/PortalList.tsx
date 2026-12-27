import { useQuery } from "@tanstack/react-query";
import { api, Card, DateText, EmptyState, ErrorBox, LinkButton, Loading, Money, PageHead, Stack, t } from "../../kit";
import { portalApi, StatusBadge } from "./parts.tsx";
import type { PortalQuote } from "./types/index.ts";

export default function ClientPortalQuotes() {
  const query = useQuery({
    queryKey: ["quotes", "portal"],
    queryFn: () => api.get<{ quotes: PortalQuote[] }>(portalApi),
  });
  const quotes = query.data?.quotes ?? [];
  return (
    <Stack gap="large">
      <PageHead title={t("Quotes")} sub={t("Your quotes")} />
      <ErrorBox error={query.error} />
      {query.isPending && <Loading />}
      {query.data && quotes.length === 0 && (
        <Card>
          <EmptyState title={t("No quotes yet")} text={t("Quotes that your office shares with you appear here.")} />
        </Card>
      )}
      {quotes.length > 0 && (
        <Card>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Quote Number")}</th>
                  <th scope="col">{t("Title")}</th>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Valid Until")}</th>
                  <th scope="col" className="end">{t("Amount")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {quotes.map((quote) => (
                  <tr key={quote.id}>
                    <td data-label={t("Quote Number")}><span data-raw="">{quote.quote_number}</span></td>
                    <td data-label={t("Title")}><span data-raw="">{quote.title}</span></td>
                    <td data-label={t("Date")}><DateText value={quote.created_at} /></td>
                    <td data-label={t("Valid Until")}>
                      <DateText value={quote.valid_until} />
                      {quote.is_expired && <span className="muted"> ({t("Expired")})</span>}
                    </td>
                    <td data-label={t("Amount")} className="end"><Money value={quote.total_amount} currency={quote.currency_code} /></td>
                    <td data-label={t("Status")}><StatusBadge status={quote.status} /></td>
                    <td data-label={t("Actions")}><LinkButton to={`/client-portal/quotes/${quote.id}`} small>{t("View")}</LinkButton></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </Stack>
  );
}
