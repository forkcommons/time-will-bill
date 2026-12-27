import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api, Card, Data, DataTable, DateText, Grid, LinkButton, Money, PageHead, Stack, StatTile, t, useLive, useSettings,
  type Page,
} from "../../kit";
import { methodLabel, paymentMethods, paymentStatuses, paymentsApi, StatusBadge } from "./parts.tsx";
import type { Payment, PaymentStats } from "./types/index.ts";

export default function PaymentList() {
  const client = useQueryClient();
  const settings = useSettings();
  const [address] = useSearchParams();
  const filters = Object.fromEntries(
    ["status", "method", "date_from", "date_to", "invoice_id"]
      .map((name) => [name, address.get(name) ?? ""])
      .filter(([, value]) => value !== ""),
  );
  const stats = useQuery({
    queryKey: ["payments", "stats", filters],
    queryFn: () => api.get<PaymentStats>(`${paymentsApi}/stats`, filters),
  });
  useLive("payment.", () => {
    void client.invalidateQueries({ queryKey: ["payments"] });
  });
  const bulk = async (path: string, body: unknown) => {
    const reply = await api.post<{ message?: string }>(`${paymentsApi}/${path}`, body);
    await client.invalidateQueries({ queryKey: ["payments"] });
    return reply;
  };
  const changeStatus = (status: string) => (ids: (string | number)[]) => bulk("bulk-status", { payment_ids: ids, status });
  const currency = settings.currency;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Payments")}
        sub={t("Payments recorded against bills")}
        actions={<LinkButton to="/payments/new" variant="primary">{t("Record Payment")}</LinkButton>}
      />
      {stats.data && (
        <Grid min={11}>
          <StatTile label={t("Payments")} value={stats.data.total_payments} />
          <StatTile label={t("Total amount")} value={<Money value={stats.data.total_amount} currency={currency} />} />
          <StatTile label={t("Fees")} value={<Money value={stats.data.total_fees} currency={currency} />} />
          <StatTile label={t("Net amount")} value={<Money value={stats.data.total_net} currency={currency} />} />
        </Grid>
      )}
      <Card>
        <DataTable<Payment>
          id="payments"
          load={(params) => api.get<Page<Payment>>(paymentsApi, params)}
          filters={[
            { name: "status", label: t("Status"), options: paymentStatuses() },
            { name: "method", label: t("Method"), options: paymentMethods() },
            { name: "date_from", label: t("From"), type: "date" },
            { name: "date_to", label: t("To"), type: "date" },
          ]}
          rowLink={(payment) => `/payments/${payment.id}`}
          actions={[
            { label: t("Mark Completed"), run: changeStatus("completed") },
            { label: t("Mark Pending"), run: changeStatus("pending") },
            { label: t("Mark Failed"), run: changeStatus("failed") },
            { label: t("Mark Refunded"), run: changeStatus("refunded") },
            {
              label: t("Delete"),
              confirm: t("The chosen payments are removed. The paid amounts of their bills go down again."),
              run: (ids) => bulk("bulk-delete", { payment_ids: ids }),
            },
          ]}
          exports={[{ label: t("Excel"), path: `${paymentsApi}/export?format=xlsx` }]}
          columns={[
            { id: "invoice_number", label: t("Invoice"), sort: true, render: (payment) => <Data>{payment.invoice_number}</Data> },
            { id: "client_name", label: t("Client"), render: (payment) => <Data>{payment.client_name}</Data> },
            { id: "payment_date", label: t("Date"), sort: true, render: (payment) => <DateText value={payment.payment_date} /> },
            { id: "method", label: t("Method"), sort: true, render: (payment) => methodLabel(payment.method) },
            { id: "reference", label: t("Reference"), render: (payment) => <Data>{payment.reference ?? "—"}</Data> },
            { id: "status", label: t("Status"), sort: true, render: (payment) => <StatusBadge status={payment.status} /> },
            { id: "amount", label: t("Amount"), sort: true, end: true, render: (payment) => <Money value={payment.amount} currency={payment.currency ?? undefined} /> },
          ]}
          empty={{
            title: t("No payments yet"),
            text: t("Record a payment against a bill to start tracking what was received."),
            action: <LinkButton to="/payments/new" variant="primary">{t("Record Payment")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
