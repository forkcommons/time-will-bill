//! Area `credits`: credit notes against bills (the old program's "Credit notes"): full, partial
//! and free amount credit notes, issuing them, the PDF and the two electronic XML forms.
//! Old: `app/services/credit_note_service.py`, `app/models/payments.py` (`CreditNote`),
//! `app/routes/api_v1.py` and `app/routes/credit_notes.py`.

pub mod api;
pub mod import;
pub mod pdf;
pub mod rules;
pub mod store;
pub mod xml;

use twb_core::{Area, Money, Need, Setting};

/// The amount that a person types here is taken, also when this person may not see prices.
const TYPED: &[&str] = &["amount"];

const fn read() -> Need {
    Need::signed_in().token("read:invoices")
}

const fn write() -> Need {
    Need::signed_in().token("write:invoices")
}

pub fn area() -> Area {
    Area::new("credits")
        .module("invoices")
        .settings(&[Setting::text(
            "credit_note_prefix",
            "CN",
            "Credit note number prefix",
        )])
        .price_keys(&[
            "amount",
            "subtotal",
            "tax_amount",
            "tax2_amount",
            "total_amount",
            "unit_price",
            "discount_amount",
            "taxable",
        ])
        .routes(|r| {
            r.get("/api/v1/credit-notes", read(), api::list)
                .post("/api/v1/credit-notes", write().takes(TYPED), api::create)
                .get("/api/v1/credit-notes/{id}", read(), api::get)
                .put(
                    "/api/v1/credit-notes/{id}",
                    write().takes(TYPED),
                    api::update,
                )
                .patch(
                    "/api/v1/credit-notes/{id}",
                    write().takes(TYPED),
                    api::update,
                )
                .delete("/api/v1/credit-notes/{id}", write(), api::delete)
                .post("/api/v1/credit-notes/{id}/issue", write(), api::issue)
                .get(
                    "/api/v1/credit-notes/{id}/pdf",
                    read().file_money(Money::Prices),
                    api::pdf_download,
                )
                .get(
                    "/api/v1/credit-notes/{id}/ubl",
                    read().file_money(Money::Prices),
                    api::ubl_download,
                )
                .get(
                    "/api/v1/credit-notes/{id}/fatturapa",
                    read().file_money(Money::Prices),
                    api::fatturapa_download,
                )
        })
        .events(&["credit_note.created"])
}

twb_core::export_types!(
    "credits",
    store::CreditNote,
    store::CreditNoteItem,
    store::CreditNoteView,
    rules::TaxLineView,
    twb_core::Page<store::CreditNoteView>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "credits");
    }
}
