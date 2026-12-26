import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, Data, ErrorBox, Form, Loading, PageHead, t, useToast, type Field, type Values } from "../../kit";
import { paymentMethods, paymentStatuses, paymentsApi } from "./parts.tsx";
import type { Payment } from "./types/index.ts";

export default function PaymentEdit() {
  const { id = "" } = useParams();
  const base = `${paymentsApi}/${encodeURIComponent(id)}`;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({ queryKey: ["payments", "one", id], queryFn: () => api.get<{ payment: Payment }>(base) });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const payment = query.data.payment;
  const fields: Field[] = [
    { name: "amount", label: t("Amount"), type: "money", required: true },
    { name: "currency", label: t("Currency"), type: "text", maxLength: 3, help: t("Three letters, for example USD") },
    { name: "payment_date", label: t("Payment Date"), type: "date", required: true },
    { name: "method", label: t("Payment Method"), type: "choice", options: paymentMethods() },
    { name: "status", label: t("Status"), type: "choice", options: paymentStatuses() },
    { name: "reference", label: t("Reference/Transaction ID"), type: "text", maxLength: 100 },
    { name: "gateway_transaction_id", label: t("Gateway Transaction ID"), type: "text", maxLength: 255 },
    { name: "gateway_fee", label: t("Gateway Fee"), type: "money" },
    { name: "notes", label: t("Notes"), type: "textarea" },
  ];
  const submit = async (values: Values) => {
    await api.put(`${base}`, {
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
    toast(t("Payment updated successfully"));
    await navigate(`/payments/${payment.id}`);
  };
  return (
    <>
      <PageHead
        title={t("Edit Payment #{id}", { id: payment.id })}
        sub={<><Data>{payment.invoice_number}</Data> · <Data>{payment.client_name}</Data></>}
        back={{ to: `/payments/${payment.id}`, label: t("Payment") }}
      />
      <Card>
        <Form
          fields={fields}
          values={{
            amount: payment.amount,
            currency: payment.currency ?? "",
            payment_date: payment.payment_date,
            method: payment.method ?? "",
            status: payment.status,
            reference: payment.reference ?? "",
            gateway_transaction_id: payment.gateway_transaction_id ?? "",
            gateway_fee: payment.gateway_fee ?? "",
            notes: payment.notes ?? "",
          }}
          submitLabel={t("Update Payment")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/payments/${payment.id}`)}
          onSubmit={submit}
        />
      </Card>
    </>
  );
}
