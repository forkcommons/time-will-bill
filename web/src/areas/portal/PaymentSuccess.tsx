import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import { api, Card, ErrorBox, LinkButton, Loading, PageHead, Stack, t } from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { PaymentSuccess as PaymentSuccessReply } from "./types/index.ts";

export default function PortalPaymentSuccess() {
  const [params] = useSearchParams();
  const invoiceId = params.get("invoice_id") ?? "";
  const token = params.get("token") ?? "";
  const query = useQuery({
    queryKey: ["portal", "payment-success", invoiceId, token],
    queryFn: () => api.get<PaymentSuccessReply>(`${portalApi}/payment/success`, { invoice_id: invoiceId, token }),
    enabled: Boolean(invoiceId),
  });
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Payment")} sub={t("Payment return")} back={{ to: "/client-portal/invoices", label: t("Invoices") }} />
      {!invoiceId && <Card><p>{t("Invalid payment return.")}</p></Card>}
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {invoiceId && query.isPending && <Loading />}
      {query.data && (
        <Card title={t("Payment")}>
          <Stack gap="small">
            <p>{query.data.message}</p>
            <div>
              <LinkButton to={`/client-portal/invoices/${query.data.invoice_id}`} variant="primary">
                {t("View Invoice")}
              </LinkButton>
            </div>
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
