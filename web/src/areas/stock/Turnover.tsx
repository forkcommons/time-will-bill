import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Badge, Card, DateText, ErrorBox, Form, Loading, Num, PageHead, Stack, t, type Tone, type Values } from "../../kit";
import { Name, StockNav, reportsApi } from "./parts.tsx";
import type { TurnoverReport, TurnoverItem } from "./types/index.ts";

function statusOf(item: TurnoverItem): { label: string; tone: Tone } {
  if (item.turnover_rate >= 4) return { label: t("Fast Moving"), tone: "good" };
  if (item.turnover_rate >= 2) return { label: t("Normal"), tone: "info" };
  if (item.turnover_rate >= 1) return { label: t("Slow Moving"), tone: "warn" };
  return { label: t("Very Slow"), tone: "bad" };
}

export default function TurnoverPage() {
  const [range, setRange] = useState<{ start_date?: string; end_date?: string }>({});
  const query = useQuery({
    queryKey: ["stock", "turnover", range.start_date, range.end_date],
    queryFn: () => api.get<TurnoverReport>(`${reportsApi}/turnover`, range),
  });
  const submit = (values: Values) => {
    setRange({ start_date: values.date_from ? String(values.date_from) : undefined, end_date: values.date_to ? String(values.date_to) : undefined });
  };
  const report = query.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Inventory Turnover Analysis")} sub={t("Item turnover rates and sales analysis")} back={{ to: "/inventory/reports", label: t("Reports") }} />
      <StockNav />
      <Card>
        <Form
          noGuard
          fields={[
            { name: "date_from", label: t("Date From"), type: "date" },
            { name: "date_to", label: t("Date To"), type: "date" },
          ]}
          submitLabel={t("Filter")}
          onSubmit={submit}
        />
      </Card>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {report && (
        <Card title={t("Turnover")}>
          <p className="muted">
            <DateText value={report.start_date} /> – <DateText value={report.end_date} />
          </p>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Item")}</th>
                  <th scope="col">{t("SKU")}</th>
                  <th scope="col" className="end">{t("Total Sold")}</th>
                  <th scope="col" className="end">{t("Avg Stock Level")}</th>
                  <th scope="col" className="end">{t("Turnover Rate")}</th>
                  <th scope="col" className="end">{t("Days on Hand")}</th>
                  <th scope="col">{t("Status")}</th>
                </tr>
              </thead>
              <tbody>
                {report.items.length === 0 && (
                  <tr>
                    <td colSpan={7} className="muted">{t("No sales data found for the selected period.")}</td>
                  </tr>
                )}
                {report.items.map((item) => {
                  const status = statusOf(item);
                  return (
                    <tr key={item.item_id}>
                      <td data-label={t("Item")}><Link to={`/inventory/items/${item.item_id}`}><Name>{item.name}</Name></Link></td>
                      <td data-label={t("SKU")}><Name>{item.sku}</Name></td>
                      <td data-label={t("Total Sold")} className="end"><Num value={item.quantity_sold} /></td>
                      <td data-label={t("Avg Stock Level")} className="end"><Num value={item.avg_stock} /></td>
                      <td data-label={t("Turnover Rate")} className="end"><Num value={item.turnover_rate} decimals={2} /></td>
                      <td data-label={t("Days on Hand")} className="end"><Num value={item.days_on_hand} decimals={2} /></td>
                      <td data-label={t("Status")}><Badge tone={status.tone}>{status.label}</Badge></td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </Stack>
  );
}
