//! Area `payments`: payments recorded against bills, their updates, refunds, bulk actions, the
//! statistics and analytics doors, payment gateways and transactions. The old program:
//! `app/services/payment_service.py`, `app/routes/payments.py`, `app/routes/api_v1_payments.py`,
//! `app/services/payment_gateway_service.py` and the payment parts of `app/routes/analytics.py`.

pub mod api;
pub mod export;
pub mod gateway;
pub mod import;
pub mod report;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

/// The amount that a person types here is taken, also when this person may not see prices.
const TYPED: &[&str] = &["amount"];

const fn read() -> Need {
    Need::signed_in().token("read:payments")
}

const fn write() -> Need {
    Need::signed_in().token("write:payments")
}

const fn analytics() -> Need {
    Need::signed_in().token("read:payments").module("analytics")
}

pub fn area() -> Area {
    Area::new("payments")
        .price_keys(TYPED)
        .module("payments")
        .price_keys(&["gateway_fee", "net_amount", "total_fees", "total_net"])
        .settings(&[
            Setting::bool(
                "send_payment_receipt_email",
                true,
                "Send a payment receipt to the client",
            ),
            Setting::bool("ui_show_payments", true, "Show Payments in the menu").person(),
        ])
        .routes(|r| {
            r.get("/api/v1/payments", read(), api::list)
                .post("/api/v1/payments", write().takes(TYPED), api::create)
                .get("/api/v1/payments/stats", read(), api::stats)
                .get("/api/v1/payments/export", read(), api::export_file)
                .post("/api/v1/payments/bulk-delete", write(), api::bulk_delete)
                .post("/api/v1/payments/bulk-status", write(), api::bulk_status)
                .get("/api/v1/payments/{id}", read(), api::get)
                .put("/api/v1/payments/{id}", write().takes(TYPED), api::update)
                .patch("/api/v1/payments/{id}", write().takes(TYPED), api::update)
                .delete("/api/v1/payments/{id}", write(), api::delete)
                .post(
                    "/api/v1/payments/{id}/refund",
                    write().takes(TYPED),
                    api::refund,
                )
                .get(
                    "/api/v1/analytics/payments-over-time",
                    analytics(),
                    api::payments_over_time,
                )
                .get(
                    "/api/v1/analytics/payments-by-status",
                    analytics(),
                    api::payments_by_status,
                )
                .get(
                    "/api/v1/analytics/payments-by-method",
                    analytics(),
                    api::payments_by_method,
                )
                .get(
                    "/api/v1/analytics/payment-summary",
                    analytics(),
                    api::payment_summary,
                )
                .get(
                    "/api/v1/analytics/revenue-vs-payments",
                    analytics(),
                    api::revenue_vs_payments,
                )
        })
        .events(&[
            "payment.created",
            "payment.processed",
            "payment.failed",
            "payment.refunded",
        ])
}

twb_core::export_types!(
    "payments",
    store::Payment,
    store::Created,
    store::BulkResult,
    report::PaymentStats,
    report::StatGroup,
    gateway::PaymentGateway,
    gateway::PaymentTransaction,
    twb_core::Page<store::Payment>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "payments");
    }
}
