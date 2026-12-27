// A card payment gateway with made-up test keys.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the gateway", "/api/v1/payment-gateways", {
    name: "Walk Stripe",
    provider: "stripe",
    is_test_mode: true,
    api_key: "sk_test_walk",
    publishable_key: "pk_test_walk",
    webhook_secret: "whsec_walk",
  }, "gateway", "id");
  if (id) o.sample("/payment-gateways/payment-success/1", o.ids.billSent);
}
