import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, Card, Data, Facts, Form, Money, PageHead, Stack, t, today, useToast, type Field, type Values,
} from "../../kit";
import { paymentMethods, paymentStatuses, paymentsApi } from "./parts.tsx";
import type { Payment } from "./types/index.ts";

interface InvoiceRow {
  id: number;
  invoice_number: string;
  printed_number?: string | null;
  client_name: string;
  status: string;
  total_amount?: number | string | null;
  amount_paid?: number | string | null;
  outstanding?: number | string | null;
  currency_code: string;
}

export default function PaymentCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [chosen, setChosen] = useState("");
  const invoices = useQuery({
    queryKey: ["payments", "invoices"],
    queryFn: async () => {
      const reply = await api.get<{ invoices?: InvoiceRow[]; items?: InvoiceRow[] }>("/api/v1/invoices", { per_page: 100 });
      return reply.invoices ?? reply.items ?? [];
    },
  });
  const open = (invoices.data ?? []).filter((invoice) => invoice.status !== "cancelled");
  const selected = open.find((invoice) => String(invoice.id) === chosen);
  const fields: Field[] = [
    {
      name: "invoice_id",
      label: t("Invoice"),
      type: "choice",
      required: true,
      options: open.map((invoice) => ({
        value: invoice.id,
        label: `${invoice.printed_number || invoice.invoice_number} - ${invoice.client_name} (${t("Outstanding")}: ${invoice.outstanding ?? 0} ${invoice.currency_code})`,
      })),
      help: t("Select the invoice for which you're recording this payment"),
    },
    { name: "amount", label: t("Amount"), type: "money", required: true, help: t("Payment amount") },
    { name: "currency", label: t("Currency"), type: "text", maxLength: 3, help: t("Three letters, for example USD") },
    { name: "payment_date", label: t("Payment Date"), type: "date", required: true },
    { name: "method", label: t("Payment Method"), type: "choice", options: paymentMethods() },
    { name: "status", label: t("Status"), type: "choice", options: paymentStatuses(), help: t("Payment status") },
    { name: "reference", label: t("Reference/Transaction ID"), type: "text", maxLength: 100, help: t("Check number, transaction ID, etc.") },
    { name: "gateway_transaction_id", label: t("Gateway Transaction ID"), type: "text", maxLength: 255, help: t("Payment gateway transaction ID") },
    { name: "gateway_fee", label: t("Gateway Fee"), type: "money", help: t("Transaction or processing fee") },
    { name: "notes", label: t("Notes"), type: "textarea", help: t("Additional payment notes") },
  ];
  const submit = async (values: Values) => {
    const reply = await api.post<{ payment: Payment; warning?: string }>(paymentsApi, {
      invoice_id: Number(values.invoice_id),
      amount: values.amount,
      currency: values.currency,
      payment_date: values.payment_date,
      method: values.method,
      status: values.status,
      reference: values.reference,
      gateway_transaction_id: values.gateway_transaction_id,
      gateway_fee: values.gateway_fee,
      notes: values.notes,
    });
    await client.invalidateQueries({ queryKey: ["payments"] });
    if (reply.warning) toast(reply.warning, { tone: "bad" });
    else toast(t("Payment created successfully"));
    await navigate(`/payments/${reply.payment.id}`);
  };
  return (
    <>
      <PageHead
        title={t("Record New Payment")}
        sub={t("Record a payment received against a bill")}
        back={{ to: "/payments", label: t("Payments") }}
      />
      <Card>
        <Form
          key={chosen || "none"}
          fields={fields}
          values={{
            invoice_id: chosen,
            amount: selected?.outstanding ?? "",
            currency: selected?.currency_code ?? "",
            payment_date: today(),
            status: "completed",
          }}
          onChange={(values) => {
            const next = values.invoice_id ? String(values.invoice_id) : "";
            if (next !== chosen) setChosen(next);
          }}
          submitLabel={t("Record Payment")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/payments")}
          onSubmit={submit}
        >
          {selected && (
            <Stack>
              <h3>{t("Invoice Details")}</h3>
              <Facts items={[
                [t("Invoice"), <Data>{selected.printed_number || selected.invoice_number}</Data>],
                [t("Client"), <Data>{selected.client_name}</Data>],
                [t("Total Amount"), <Money value={selected.total_amount ?? 0} currency={selected.currency_code} />],
                [t("Already Paid"), <Money value={selected.amount_paid ?? 0} currency={selected.currency_code} />],
                [t("Outstanding"), <Money value={selected.outstanding ?? 0} currency={selected.currency_code} />],
              ]} />
            </Stack>
          )}
        </Form>
      </Card>
    </>
  );
}
