//! Area `onlinepay`: online payment of bills through Stripe, PayPal and Mollie. Old:
//! `app/routes/payment_gateways.py`, `app/services/payment_gateway_service.py`,
//! `app/services/checkout_service.py`, `app/models/payment_gateway.py`,
//! `app/utils/stripe_integration.py`, `app/payments/*`, `app/templates/payment_gateways/*`.
//!
//! Gateways, gateway transactions and Stripe PaymentIntents/refunds live in the `payments` area
//! and are called from here; this area adds checkout sessions, the PayPal and Mollie providers,
//! webhook checks and the online payment doors and screens.

pub mod api;
pub mod checkout;
pub mod mollie;
pub mod paypal;
pub mod providers;
pub mod rules;
pub mod store;
pub mod stripe;

use twb_core::{Area, Need, Setting};

const MODULE: &str = "payment_gateways";

fn public_gateways(r: &twb_core::Reader) -> twb_core::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for gateway in twb_payments::gateway::list_gateways(r)? {
        if !gateway.is_active {
            continue;
        }
        if api::gateway_problem(r, &gateway)?.is_some() {
            continue;
        }
        out.push((gateway.provider, gateway.name));
    }
    Ok(out)
}

pub fn area() -> Area {
    providers::register();
    Area::new("onlinepay")
        .bill_pay(twb_core::BillPayHook {
            gateways: std::sync::Arc::new(public_gateways),
        })
        .settings(&[
            Setting::bool("ui_show_payment_gateways", true, "Show Payment Gateways").person(),
        ])
        .settings_page("onlinepay", &["ui_show_payment_gateways"])
        .routes(|r| {
            r.get(
                "/api/v1/payment-gateways",
                Need::admin_or("manage_payment_gateways").module(MODULE),
                api::list_gateways,
            )
            .post(
                "/api/v1/payment-gateways",
                Need::admin_or("manage_payment_gateways").module(MODULE),
                api::create_gateway,
            )
            .get(
                "/api/v1/invoices/{id}/pay",
                Need::signed_in().module(MODULE),
                api::pay_page,
            )
            .post(
                "/api/v1/invoices/{id}/pay",
                Need::signed_in().module(MODULE),
                api::pay_invoice,
            )
            .post(
                "/api/v1/payment-gateways/stripe/webhook",
                Need::public("receiving Stripe webhook events"),
                api::stripe_webhook,
            )
            .post(
                "/api/v1/payment-gateways/paypal/webhook",
                Need::public("receiving PayPal webhook events"),
                api::paypal_webhook,
            )
            .post(
                "/api/v1/payment-gateways/mollie/webhook",
                Need::public("receiving Mollie webhook events"),
                api::mollie_webhook,
            )
            .post(
                "/api/v1/public/bills/{token}/pay",
                Need::public("a client pays a bill with its private link").allows_client(),
                api::public_pay,
            )
            .get(
                "/public/bills/{token}/return",
                Need::public("a payer returns from a gateway to a bill's private link")
                    .allows_client(),
                api::public_return,
            )
        })
}

twb_core::export_types!(
    "onlinepay",
    twb_payments::gateway::PaymentGateway,
    api::GatewayInput,
    api::PayInvoice,
    api::PayInfo,
    api::StartCheckoutReply,
    twb_core::Page<twb_payments::gateway::PaymentGateway>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "onlinepay");
    }
}
