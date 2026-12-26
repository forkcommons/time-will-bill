import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, ErrorBox, Loading, PageHead, Stack, t } from "../../kit";
import { quotesApi } from "./parts.tsx";
import { QuoteForm } from "./QuoteForm.tsx";
import type { Quote } from "./types/index.ts";

export default function QuoteEdit() {
  const { id = "" } = useParams();
  const query = useQuery({
    queryKey: ["quotes", "one", id],
    queryFn: () => api.get<{ quote: Quote }>(`${quotesApi}/${encodeURIComponent(id)}`),
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const quote = query.data.quote;
  if (quote.status !== "draft") {
    return (
      <Stack gap="large">
        <PageHead title={t("Edit Quote")} sub={<span data-raw="">{quote.quote_number}</span>} back={{ to: `/quotes/${quote.id}`, label: t("Quote Details") }} />
        <p>{t("Only draft quotes can be edited")}</p>
      </Stack>
    );
  }
  return (
    <Stack gap="large">
      <PageHead title={t("Edit Quote")} sub={<span data-raw="">{quote.quote_number}</span>} back={{ to: `/quotes/${quote.id}`, label: t("Quote Details") }} />
      <QuoteForm mode="edit" quote={quote} />
    </Stack>
  );
}
