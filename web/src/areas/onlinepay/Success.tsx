import { useParams } from "react-router";
import { Card, LinkButton, PageHead, Stack, t } from "../../kit";

export default function PaymentSuccess() {
  const { invoice_id = "" } = useParams();
  const id = Number(invoice_id);
  const invoicePath = `/invoices/${Number.isFinite(id) && id > 0 ? id : invoice_id}`;
  return (
    <Stack gap="large">
      <PageHead title={t("Payment processed successfully.")} />
      <Card>
        <Stack>
          <p>{t("Thank you. The payment was received and the invoice shows it.")}</p>
          <div>
            <LinkButton to={invoicePath} variant="primary">{t("Open invoice")}</LinkButton>
          </div>
        </Stack>
      </Card>
    </Stack>
  );
}
