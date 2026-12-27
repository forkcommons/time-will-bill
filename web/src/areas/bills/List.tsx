import { useState } from "react";
import { useSearchParams } from "react-router";
import {
  api, Card, DataTable, DateText, Grid, LinkButton, Money, PageHead, Row, Stack, StatTile, formatMoney, t, tn, useLive, useToast,
  type Page,
} from "../../kit";
import { useQueryClient } from "@tanstack/react-query";
import { invoicesApi, StatusBadge, statusNames } from "./parts.tsx";
import type { Bulk, Row as Bill, Summary } from "./types/index.ts";

type Answer = Page<Bill> & { summary: Summary[] };

export default function InvoiceList() {
  const [address] = useSearchParams();
  const client = useQueryClient();
  const toast = useToast();
  const [sums, setSums] = useState<Summary[]>([]);
  const [skipped, setSkipped] = useState<string[]>([]);
  const narrowed = { project_id: address.get("project_id") ?? "", client_id: address.get("client_id") ?? "" };
  useLive("invoice.", () => void client.invalidateQueries({ queryKey: ["invoices"] }));

  const bulk = async (path: string, body: unknown) => {
    const done = await api.post<Bulk>(`${invoicesApi}/${path}`, body);
    setSkipped([...done.skipped, ...done.warnings]);
    toast(tn("{count} invoice changed", "{count} invoices changed", done.done));
    await client.invalidateQueries({ queryKey: ["invoices"] });
  };
  const status = (status: string) => (ids: (string | number)[]) => bulk("bulk-status", { invoice_ids: ids, status });

  return (
    <Stack gap="large">
      <PageHead title={t("Invoices")} actions={<LinkButton to="/invoices/new" variant="primary">{t("New Invoice")}</LinkButton>} />
      {sums.map((sum) => (
        <Grid key={sum.currency_code} min={11}>
          <StatTile label={t("Total Invoices")} value={sum.total_invoices} />
          <StatTile label={t("Total Amount")} value={<Money value={sum.total_amount} currency={sum.currency_code} />} />
          <StatTile label={t("Paid")} tone="good" value={<Money value={sum.paid_amount} currency={sum.currency_code} />} />
          <StatTile label={t("Outstanding")} tone="warn" value={<Money value={sum.outstanding_amount} currency={sum.currency_code} />} />
          <StatTile label={t("Overdue")} tone="bad" value={<Money value={sum.overdue_amount} currency={sum.currency_code} />} />
          {sum.overpaid_amount > 0 && <p role="status">{t("Paid more than the bill: {amount}", { amount: formatMoney(sum.overpaid_amount, sum.currency_code) })}</p>}
        </Grid>
      ))}
      {skipped.length > 0 && (
        <Card title={t("Left alone")}>
          {skipped.map((line) => <p key={line} data-raw="">{line}</p>)}
        </Card>
      )}
      <DataTable<Bill>
        id="invoices"
        load={async (params) => {
          const answer = await api.get<Answer>(invoicesApi, { ...params, ...narrowed });
          setSums(answer.summary);
          return answer;
        }}
        rowLink={(bill) => `/invoices/${bill.id}`}
        filters={[
          { name: "status", label: t("Status"), options: Object.entries(statusNames()).map(([value, label]) => ({ value, label })) },
          {
            name: "payment_status",
            label: t("Payment"),
            options: [
              { value: "unpaid", label: t("Unpaid") },
              { value: "partially_paid", label: t("Partially paid") },
              { value: "fully_paid", label: t("Fully paid") },
              { value: "overpaid", label: t("Overpaid") },
            ],
          },
        ]}
        columns={[
          { id: "number", label: t("Number"), sort: true, render: (b) => <span data-raw="">{b.printed_number || b.invoice_number}</span> },
          {
            id: "client",
            label: t("Client"),
            sort: true,
            render: (b) => (
              <Row>
                <span data-raw="">{b.client_name}</span>
                {b.project_name && <span className="muted" data-raw="">{b.project_name}</span>}
              </Row>
            ),
          },
          { id: "issued", label: t("Issued"), sort: true, render: (b) => <DateText value={b.issue_date} /> },
          { id: "due", label: t("Due"), sort: true, render: (b) => <DateText value={b.due_date} /> },
          { id: "status", label: t("Status"), sort: true, render: (b) => <StatusBadge status={b.is_overdue ? "overdue" : b.status} /> },
          { id: "total", label: t("Total"), sort: true, end: true, render: (b) => <Money value={b.total_amount} currency={b.currency_code} /> },
          {
            id: "outstanding",
            label: t("Outstanding"),
            end: true,
            render: (b) => (
              <Stack gap="small">
                <Money value={b.outstanding} currency={b.currency_code} />
                {b.overpaid_amount > 0 && <span className="muted">{t("Paid more than the bill: {amount}", { amount: formatMoney(b.overpaid_amount, b.currency_code) })}</span>}
              </Stack>
            ),
          },
        ]}
        actions={[
          { label: t("Mark sent"), run: status("sent") },
          { label: t("Mark paid"), run: status("paid") },
          { label: t("Cancel invoices"), run: status("cancelled"), confirm: t("The work on the chosen invoices becomes unbilled again.") },
          { label: t("Assign from the series"), run: (ids) => bulk("bulk-assign-series", { invoice_ids: ids }) },
          { label: t("Delete drafts"), run: (ids) => bulk("bulk-delete", { invoice_ids: ids }), confirm: t("The chosen invoices are removed. Their work becomes unbilled again.") },
        ]}
        exports={[
          { label: t("CSV"), path: `${invoicesApi}/export?format=csv` },
          { label: t("Excel"), path: `${invoicesApi}/export?format=xlsx` },
        ]}
        empty={{ title: t("No invoices yet"), text: t("Bill your unbilled work, or type the lines yourself."), action: <LinkButton to="/invoices/new">{t("New Invoice")}</LinkButton> }}
      />
    </Stack>
  );
}
