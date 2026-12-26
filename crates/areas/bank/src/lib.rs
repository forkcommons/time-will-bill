//! Area `bank`: bank statement lines (CSV and CAMT.053), suggested open bills, and the match that
//! records the payment. The old program: `app/services/bank_reconciliation_service.py`.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need};

pub fn area() -> Area {
    const ADMIN: Need = Need::admin().module("payments");
    Area::new("bank").routes(|r| {
        r.get("/api/v1/bank/transactions", ADMIN, api::list)
            .post("/api/v1/bank/import", ADMIN, api::import)
            .post(
                "/api/v1/bank/transactions/{id}/confirm",
                ADMIN,
                api::confirm,
            )
            .post(
                "/api/v1/bank/transactions/{id}/ignore",
                ADMIN,
                api::ignore,
            )
    })
}

twb_core::export_types!(
    "bank",
    store::BankTransaction,
    rules::MatchSuggestion,
    store::QueueItem,
    store::QueueReply,
    store::ImportReply,
    store::ConfirmReply,
    store::IgnoreReply,
    store::PaymentView,
);
