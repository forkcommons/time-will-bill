import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";
import { gatewaysApi, providerOptions } from "./parts.tsx";
import type { PaymentGateway } from "./types/index.ts";

const fields = (): Field[] => [
  {
    name: "name",
    label: t("Gateway Name"),
    type: "text",
    required: true,
    placeholder: t("e.g., Stripe Production"),
    help: t("A descriptive name for this gateway configuration"),
  },
  {
    name: "provider",
    label: t("Provider"),
    type: "choice",
    required: true,
    placeholder: t("Select provider..."),
    options: providerOptions(),
  },
  {
    name: "api_key",
    label: t("API Key"),
    type: "password",
    required: true,
    placeholder: t("sk_test_..."),
    help: t("Your Stripe secret key"),
    showIf: (values: Values) => values.provider === "stripe",
  },
  {
    name: "publishable_key",
    label: t("Publishable Key"),
    type: "text",
    required: true,
    placeholder: t("pk_test_..."),
    help: t("Your Stripe publishable key"),
    showIf: (values: Values) => values.provider === "stripe",
  },
  {
    name: "webhook_secret",
    label: t("Webhook Secret"),
    type: "password",
    placeholder: t("whsec_..."),
    help: t("Webhook signing secret for verifying webhook events"),
    showIf: (values: Values) => values.provider === "stripe",
  },
  {
    name: "client_id",
    label: t("Client ID"),
    type: "text",
    required: true,
    showIf: (values: Values) => values.provider === "paypal",
  },
  {
    name: "client_secret",
    label: t("Client Secret"),
    type: "password",
    required: true,
    showIf: (values: Values) => values.provider === "paypal",
  },
  {
    name: "webhook_id",
    label: t("Webhook ID"),
    type: "text",
    required: true,
    help: t("PayPal webhook ID for signature verification (from PayPal Developer Dashboard). It is needed so payments are not lost."),
    showIf: (values: Values) => values.provider === "paypal",
  },
  {
    name: "mollie_api_key",
    label: t("API Key"),
    type: "password",
    required: true,
    placeholder: t("live_... or test_..."),
    help: t("Your Mollie API key (live_ for production, test_ for test mode)"),
    showIf: (values: Values) => values.provider === "mollie",
  },
  {
    name: "is_test_mode",
    label: t("Test Mode"),
    type: "switch",
    help: t("Enable test mode for development and testing"),
  },
];

export default function GatewayCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const submit = async (values: Values) => {
    const provider = String(values.provider ?? "");
    const payload: Record<string, unknown> = {
      name: values.name,
      provider,
      is_test_mode: Boolean(values.is_test_mode),
    };
    if (provider === "stripe") {
      payload.api_key = values.api_key;
      payload.publishable_key = values.publishable_key;
      payload.webhook_secret = values.webhook_secret;
    } else if (provider === "paypal") {
      payload.client_id = values.client_id;
      payload.client_secret = values.client_secret;
      payload.webhook_id = values.webhook_id;
    } else if (provider === "mollie") {
      payload.api_key = values.mollie_api_key;
    }
    await api.post<{ gateway: PaymentGateway }>(gatewaysApi, payload);
    await client.invalidateQueries({ queryKey: ["payment-gateways"] });
    toast(t("Payment gateway created successfully."));
    await navigate("/payment-gateways");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Configure Payment Gateway")}
        sub={t("Set up payment processing for online invoice payments")}
        back={{ to: "/payment-gateways", label: t("Payment Gateways") }}
      />
      <Card>
        <p>{t("If the program moves to a new web address, change the webhook address at Stripe, PayPal or Mollie in the provider's dashboard.")}</p>
      </Card>
      <Card>
        <Form
          fields={fields()}
          submitLabel={t("Save Gateway")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/payment-gateways")}
          onSubmit={submit}
        />
      </Card>
    </Stack>
  );
}
