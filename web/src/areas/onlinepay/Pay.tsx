import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, ApiError, Button, Card, Data, DateText, ErrorBox, Facts, LinkButton, Loading, Money, PageHead, Stack, formatMoney, t } from "../../kit";
import { providerLabel } from "./parts.tsx";
import type { PayInfo, StartCheckoutReply } from "./types/index.ts";

export default function PayInvoice() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const [starting, setStarting] = useState(false);
  const [startProblem, setStartProblem] = useState<unknown>(null);
  const query = useQuery({
    queryKey: ["onlinepay", "pay", id],
    queryFn: () => api.get<PayInfo>(`/api/v1/invoices/${encodeURIComponent(id)}/pay`),
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const { invoice, gateway, problem } = query.data;
  const back = { to: `/invoices/${invoice.id}`, label: t("Invoice") };
  const start = async () => {
    setStarting(true);
    setStartProblem(null);
    try {
      const reply = await api.post<StartCheckoutReply>(`/api/v1/invoices/${invoice.id}/pay`, {});
      if (reply.success && reply.url) {
        window.location.assign(reply.url);
        return;
      }
      setStartProblem(new ApiError(400, reply.message ?? t("Payment failed")));
    } catch (error) {
      setStartProblem(error);
    } finally {
      setStarting(false);
    }
  };
  return (
    <Stack gap="large">
      <PageHead title={t("Pay Invoice")} back={back} />
      <ErrorBox error={startProblem} />
      <Card title={t("Invoice")}>
        <Facts
          items={[
            [t("Invoice Number"), <Data>#{invoice.display_number}</Data>],
            [t("Amount Due"), <Money value={invoice.outstanding} currency={invoice.currency_code} />],
            [t("Due Date"), <DateText value={invoice.due_date} />],
          ]}
        />
      </Card>
      {invoice.overpaid_amount > 0 && (
        <p role="status">{t("Paid more than the bill: {amount}", { amount: formatMoney(invoice.overpaid_amount, invoice.currency_code) })}</p>
      )}
      {gateway && problem && (
        <p role="alert">{problem}</p>
      )}
      {!gateway && (
        <Card title={t("Online payment is not available")}>
          <Stack>
            <p>{t("No payment gateway configured. Please contact an administrator.")}</p>
            <div>
              <LinkButton to={back.to}>{t("Back to invoice")}</LinkButton>
            </div>
          </Stack>
        </Card>
      )}
      {gateway && (
        <Card title={t("Pay online")}>
          <Stack>
            <p>
              {t("You will be redirected to a secure {provider} payment page to complete your payment.", {
                provider: providerLabel(gateway.provider),
              })}
            </p>
            <div className="row end">
              <Button onClick={() => void navigate(back.to)}>{t("Cancel")}</Button>
              <Button variant="primary" disabled={starting || Boolean(problem) || invoice.outstanding <= 0 || invoice.status === "cancelled" || invoice.status === "written_off"} onClick={() => void start()}>
                {t("Continue to Payment")}
              </Button>
            </div>
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
