import { useParams } from "react-router";
import { Card, LinkButton, PageHead, Stack, t } from "../../kit";

export default function PaymentSuccess() {
  const { invoice_id = "" } = useParams();
  const id = Number(invoice_id);
  const invoicePath = `/invoices/${Number.isFinite(id) && id > 0 ? id : invoice_id}`;
  return (
    <Stack gap="large">
      <PageHead title={t("Payment is being confirmed.")} />
      <Card>
        <Stack>
          <p>{t("Thank you. Your payment is waiting for confirmation. The invoice shows it as paid when the payment is confirmed.")}</p>
          <div>
            <LinkButton to={invoicePath} variant="primary">{t("Open invoice")}</LinkButton>
          </div>
        </Stack>
      </Card>
    </Stack>
  );
}
