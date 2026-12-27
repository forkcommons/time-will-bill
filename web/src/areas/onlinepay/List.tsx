import { api, Badge, Card, Data, DataTable, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import { ActiveBadge, gatewaysApi, ModeBadge, providerLabel } from "./parts.tsx";
import type { PaymentGateway } from "./types/index.ts";

export default function GatewayList() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Payment Gateways")}
        sub={t("Configure payment processing")}
        actions={<LinkButton to="/payment-gateways/new" variant="primary">{t("Add Gateway")}</LinkButton>}
      />
      <Card>
        <p>{t("If the program moves to a new web address, change the webhook address at Stripe, PayPal or Mollie in the provider's dashboard.")}</p>
      </Card>
      <Card>
        <DataTable<PaymentGateway>
          id="payment-gateways"
          load={(params) => api.get<Page<PaymentGateway>>(gatewaysApi, params)}
          columns={[
            { id: "name", label: t("Name"), sort: true, render: (gateway) => <Data>{gateway.name}</Data> },
            { id: "provider", label: t("Provider"), sort: true, render: (gateway) => <Badge tone="info">{providerLabel(gateway.provider)}</Badge> },
            { id: "is_active", label: t("Status"), sort: true, render: (gateway) => <ActiveBadge active={gateway.is_active} /> },
            { id: "is_test_mode", label: t("Mode"), sort: true, render: (gateway) => <ModeBadge test={gateway.is_test_mode} /> },
          ]}
          empty={{
            title: t("No Payment Gateways"),
            text: t("Configure a payment gateway to enable online invoice payments."),
            action: <LinkButton to="/payment-gateways/new" variant="primary">{t("Add Gateway")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
