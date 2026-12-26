import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, Data, DateText, Dialog, ErrorBox, Facts, Form, LinkButton, Loading, Money, PageHead,
  Stack, t, useLive, useToast, type Values,
} from "../../kit";
import { methodLabel, paymentsApi, StatusBadge } from "./parts.tsx";
import type { Payment } from "./types/index.ts";

export default function PaymentDetail() {
  const { id = "" } = useParams();
  const base = `${paymentsApi}/${encodeURIComponent(id)}`;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [refunding, setRefunding] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const query = useQuery({ queryKey: ["payments", "one", id], queryFn: () => api.get<{ payment: Payment }>(base) });
  useLive("payment.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const payment = query.data.payment;
  const refund = async (values: Values) => {
    try {
      const reply = await api.post<{ message: string }>(`${base}/refund`, { reason: values.reason ?? null });
      setRefunding(false);
      toast(reply.message || t("Payment refunded successfully"));
      await client.invalidateQueries({ queryKey: ["payments"] });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
      throw error;
    }
  };
  const remove = async () => {
    try {
      await api.del(base);
      toast(t("Payment deleted"));
      await client.invalidateQueries({ queryKey: ["payments"] });
      await navigate("/payments");
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
      throw error;
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Payment #{id}", { id: payment.id })}
        back={{ to: "/payments", label: t("Payments") }}
        sub={<><Data>{payment.invoice_number}</Data> · <Data>{payment.client_name}</Data></>}
        actions={
          <>
            <LinkButton to={`/payments/${payment.id}/edit`}>{t("Edit")}</LinkButton>
            {payment.status === "completed" && <Button onClick={() => setRefunding(true)}>{t("Refund Payment")}</Button>}
            <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete Payment")}</Button>
          </>
        }
      />
      <Card title={t("Payment Details")}>
        <Facts items={[
          [t("Amount"), <Money value={payment.amount} currency={payment.currency ?? undefined} />],
          [t("Status"), <StatusBadge status={payment.status} />],
          [t("Payment date"), <DateText value={payment.payment_date} />],
          [t("Method"), methodLabel(payment.method)],
          [t("Invoice"), <LinkButton to={`/invoices/${payment.invoice_id}`} small>{t("Open the bill")}</LinkButton>],
          [t("Reference"), payment.reference ? <Data>{payment.reference}</Data> : <span className="muted">—</span>],
          [t("Gateway transaction"), payment.gateway_transaction_id ? <Data>{payment.gateway_transaction_id}</Data> : <span className="muted">—</span>],
          [t("Gateway fee"), payment.gateway_fee === null ? <span className="muted">—</span> : <Money value={payment.gateway_fee} currency={payment.currency ?? undefined} />],
          [t("Net amount"), payment.net_amount === null ? <span className="muted">—</span> : <Money value={payment.net_amount} currency={payment.currency ?? undefined} />],
        ]} />
      </Card>
      {payment.notes && (
        <Card title={t("Notes")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{payment.notes}</p>
        </Card>
      )}
      <Dialog open={refunding} title={t("Refund Payment")} onClose={() => setRefunding(false)}>
        <Form
          fields={[{ name: "reason", label: t("Reason"), type: "textarea", help: t("Optional. Why the payment is returned.") }]}
          submitLabel={t("Refund Payment")}
          cancelLabel={t("Cancel")}
          onCancel={() => setRefunding(false)}
          onSubmit={refund}
        />
      </Dialog>
      <ConfirmDelete
        open={deleting}
        title={t("Delete payment?")}
        lost={t("The payment of {amount} on invoice {invoice} is removed. What the bill has paid goes down by that amount.", { amount: payment.amount, invoice: payment.invoice_number })}
        label={t("Delete payment")}
        onClose={() => setDeleting(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
