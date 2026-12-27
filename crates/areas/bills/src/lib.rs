//! Area `bills`: invoices, their lines, the hours and costs on them, approval, the PDF, e-mail and
//! the private link.

pub mod api;
pub mod approve;
pub mod body;
pub mod calc;
pub mod create;
pub mod draft;
pub mod extras;
pub mod hours;
pub mod images;
pub mod import;
pub mod lines;
pub mod manage;
pub mod math;
pub mod numbering;
pub mod pdf;
pub mod public_page;
pub mod send;
pub mod sent;
pub mod status;
pub mod step_one;
pub mod store;
pub mod view;

pub use calc::recalculate;
pub use create::{NewBill, NewLine, create_bill};
pub use hours::{add_entries as add_unbilled, release_time};
pub use status::set as status;

use twb_core::{Area, Job, Money, Need, Setting};

const fn read() -> Need {
    Need::signed_in().token("read:invoices")
}

const fn write() -> Need {
    Need::signed_in().token("write:invoices")
}

/// Price keys that a draft bill, its lines and its parts take from a person who may not see prices.
const BILL_MONEY: &[&str] = &["discount_amount", "unit_price"];
const DISCOUNT: &[&str] = &["discount_amount"];
const UNIT_PRICE: &[&str] = &["unit_price"];
const AMOUNT: &[&str] = &["amount"];

const fn approvals(token: &'static str) -> Need {
    Need::signed_in().token(token).module("invoice_approvals")
}

pub fn area() -> Area {
    Area::new("bills")
        .module("invoices")
        .settings(&[
            Setting::bool("ui_show_invoices", true, "Show Invoices").person(),
            Setting::bool("ui_show_invoice_approvals", true, "Show Invoice Approvals").person(),
        ])
        .settings_page("bills", &["ui_show_invoices", "ui_show_invoice_approvals"])
        .price_keys(&[
            "subtotal",
            "amount",
            "tax2_amount",
            "amount_paid",
            "outstanding",
            "late_fee_amount",
            "discount_amount",
            "paid_amount",
            "fully_paid_amount",
            "partially_paid_amount",
            "overdue_amount",
            "outstanding_amount",
            "overpaid_amount",
        ])
        .routes(|r| {
            r.get("/api/v1/invoices", read(), api::list)
                .post("/api/v1/invoices", write().takes(BILL_MONEY), api::create)
                .get("/api/v1/invoices/export", read(), api::export)
                .get(
                    "/api/v1/invoices/number-preview",
                    Need::signed_in().token("read:invoices"),
                    api::number_preview,
                )
                .get(
                    "/api/v1/invoices/form-context",
                    Need::signed_in().token("read:invoices"),
                    api::form_context,
                )
                .get("/api/v1/invoices/work-options", read(), api::work_options)
                .post(
                    "/api/v1/clients/{id}/invoice-unbilled",
                    Need::admin_or("create_invoices").token("write:invoices"),
                    api::client_invoice_unbilled,
                )
                .post("/api/v1/invoices/from-work", write(), api::from_work)
                .post(
                    "/api/v1/invoices/from-time-entries",
                    write(),
                    api::from_time_entries,
                )
                .post("/api/v1/invoices/bulk-delete", write(), api::bulk_delete)
                .post("/api/v1/invoices/bulk-status", write(), api::bulk_status)
                .get(
                    "/api/v1/invoices/bulk-assign-series/preview",
                    read(),
                    api::assign_preview,
                )
                .post(
                    "/api/v1/invoices/bulk-assign-series",
                    write(),
                    api::assign_series,
                )
                .get("/api/v1/invoices/{id}", read(), api::get)
                .put(
                    "/api/v1/invoices/{id}",
                    write().takes(DISCOUNT),
                    api::update,
                )
                .patch(
                    "/api/v1/invoices/{id}",
                    write().takes(DISCOUNT),
                    api::update,
                )
                .delete("/api/v1/invoices/{id}", write(), api::cancel_door)
                .post("/api/v1/invoices/{id}/delete", write(), api::delete_draft)
                .post(
                    "/api/v1/invoices/{id}/generate-from-time",
                    write(),
                    api::generate_from_time,
                )
                .put(
                    "/api/v1/invoices/{id}/items",
                    write().takes(BILL_MONEY),
                    api::set_items,
                )
                .post(
                    "/api/v1/invoices/{id}/lines",
                    write().takes(BILL_MONEY),
                    api::add_line,
                )
                .put(
                    "/api/v1/invoices/{id}/lines/{line}",
                    write().takes(BILL_MONEY),
                    api::update_line,
                )
                .delete(
                    "/api/v1/invoices/{id}/lines/{line}",
                    write(),
                    api::delete_line,
                )
                .delete(
                    "/api/v1/invoices/{id}/lines/{line}/entries/{entry}",
                    write(),
                    api::remove_entry,
                )
                .post("/api/v1/invoices/{id}/regroup", write(), api::regroup)
                .post(
                    "/api/v1/invoices/{id}/regroup-costs",
                    write(),
                    api::regroup_costs,
                )
                .post(
                    "/api/v1/invoices/{id}/apply-template",
                    write(),
                    api::apply_template,
                )
                .get("/api/v1/invoices/{id}/step-1", read(), api::step_one_get)
                .post(
                    "/api/v1/invoices/{id}/step-1",
                    write().takes(DISCOUNT),
                    api::step_one_update,
                )
                .put(
                    "/api/v1/invoices/{id}/step-1",
                    write().takes(DISCOUNT),
                    api::step_one_update,
                )
                .post(
                    "/api/v1/invoices/step-1/summary",
                    Need::signed_in().token("read:invoices"),
                    api::step_one_summary,
                )
                .get("/api/v1/invoices/{id}/addable", read(), api::addable)
                .post("/api/v1/invoices/{id}/add", write(), api::add)
                .post(
                    "/api/v1/invoices/{id}/goods",
                    write().takes(UNIT_PRICE),
                    api::new_good,
                )
                .delete(
                    "/api/v1/invoices/{id}/goods/{good}",
                    write(),
                    api::remove_good,
                )
                .delete(
                    "/api/v1/invoices/{id}/costs/{cost}",
                    write(),
                    api::remove_cost,
                )
                .get(
                    "/api/v1/invoices/{id}/costs/not-logged",
                    read(),
                    api::not_logged,
                )
                .post(
                    "/api/v1/invoices/{id}/costs",
                    write().takes(AMOUNT),
                    api::log_cost,
                )
                .post(
                    "/api/v1/invoices/{id}/costs/not-logged",
                    write().takes(AMOUNT),
                    api::log_missing_cost,
                )
                .post(
                    "/api/v1/invoices/{id}/costs/not-logged/recurring",
                    write().takes(AMOUNT),
                    api::make_missing_recurring,
                )
                .post("/api/v1/invoices/{id}/costs/link", write(), api::link_costs)
                .post(
                    "/api/v1/invoices/{id}/expenses",
                    write().takes(AMOUNT),
                    api::log_expense,
                )
                .post(
                    "/api/v1/invoices/expenses/{expense}/approve",
                    Need::signed_in().token("write:invoices"),
                    api::approve_expense,
                )
                .get(
                    "/api/v1/invoices/{id}/costs/{cost}/bill",
                    read().file_money(Money::Prices),
                    api::cost_bill,
                )
                .post(
                    "/api/v1/invoices/{id}/costs/{cost}/bill",
                    write(),
                    api::cost_bill,
                )
                .get(
                    "/api/v1/invoices/{id}/expenses/{expense}/receipt",
                    read().file_money(Money::Prices),
                    api::expense_receipt,
                )
                .post(
                    "/api/v1/invoices/{id}/expenses/{expense}/receipt",
                    write(),
                    api::expense_receipt,
                )
                .get("/api/v1/invoices/{id}/images", read(), api::list_images)
                .post("/api/v1/invoices/{id}/images", write(), api::upload_image)
                .post(
                    "/api/v1/invoices/{id}/images/{image}",
                    write(),
                    api::update_image,
                )
                .post(
                    "/api/v1/invoices/{id}/images/{image}/delete",
                    write(),
                    api::delete_image,
                )
                .delete(
                    "/api/v1/invoices/{id}/images/{image}",
                    write(),
                    api::delete_image,
                )
                .get(
                    "/api/v1/invoices/{id}/images/{image}/base64",
                    read(),
                    api::image_base64,
                )
                .post(
                    "/api/v1/invoices/{id}/goods/{good}",
                    write().takes(UNIT_PRICE),
                    api::update_good,
                )
                .delete(
                    "/api/v1/invoices/{id}/expenses/{expense}",
                    write(),
                    api::remove_expense,
                )
                .post("/api/v1/invoices/{id}/status", write(), api::set_status)
                .post("/api/v1/invoices/{id}/write-off", write(), api::write_off)
                .delete(
                    "/api/v1/invoices/{id}/write-off",
                    write(),
                    api::undo_write_off,
                )
                .post("/api/v1/invoices/{id}/cancel", write(), api::cancel)
                .post("/api/v1/invoices/{id}/reissue", write(), api::reissue)
                .post("/api/v1/invoices/{id}/duplicate", write(), api::duplicate)
                .get(
                    "/api/v1/invoices/{id}/pdf",
                    read().file_money(Money::Prices),
                    api::pdf,
                )
                .get(
                    "/api/v1/invoices/{id}/sent-copies/{copy}",
                    read().file_money(Money::Prices),
                    api::sent_copy,
                )
                .get("/api/v1/invoices/{id}/export/csv", read(), api::export_one)
                .post("/api/v1/invoices/{id}/send-email", write(), api::send_email)
                .get(
                    "/api/v1/invoices/{id}/email-history",
                    read(),
                    api::email_history,
                )
                .post(
                    "/api/v1/invoices/{id}/resend-email/{mail}",
                    write(),
                    api::resend_email,
                )
                .get("/api/v1/invoices/{id}/link", read(), api::link)
                .post("/api/v1/invoices/{id}/link", write(), api::make_link)
                .delete("/api/v1/invoices/{id}/link", write(), api::revoke_link)
                .post(
                    "/api/v1/invoices/{id}/request-approval",
                    Need::admin_or("create_invoices")
                        .token("write:invoices")
                        .module("invoice_approvals"),
                    api::request_approval,
                )
                .get(
                    "/api/v1/invoice-approvals",
                    approvals("read:invoices"),
                    api::approvals,
                )
                .get(
                    "/api/v1/invoice-approvals/approvers",
                    approvals("read:invoices"),
                    api::approvers,
                )
                .get(
                    "/api/v1/invoice-approvals/{id}",
                    approvals("read:invoices"),
                    api::approval,
                )
                .post(
                    "/api/v1/invoice-approvals/{id}/approve",
                    approvals("write:invoices"),
                    api::approve_approval,
                )
                .post(
                    "/api/v1/invoice-approvals/{id}/reject",
                    approvals("write:invoices"),
                    api::reject_approval,
                )
                .get(
                    "/public/bills/{token}",
                    Need::public("a client opens the bill by its private link").allows_client(),
                    api::public_bill_page,
                )
                .get(
                    "/public/bill.css",
                    Need::public("the style of the private bill page").allows_client(),
                    api::public_bill_css,
                )
                .get(
                    "/public/bill.js",
                    Need::public("the script of the private bill page").allows_client(),
                    api::public_bill_js,
                )
                .get(
                    "/api/v1/public/bills/{token}",
                    Need::public("a client reads a bill with its private link").allows_client(),
                    api::public_bill,
                )
                .get(
                    "/api/v1/public/bills/{token}/pdf",
                    Need::public("a client downloads a bill with its private link").allows_client(),
                    api::public_pdf,
                )
        })
        .job(Job::daily("bills.mark_overdue", 0, 20, |app| async move {
            app.write(|tx| status::mark_overdue(tx).map(|_| ())).await
        }))
        .events(&[
            "invoice.created",
            "invoice.updated",
            "invoice.sent",
            "invoice.paid",
            "invoice.overdue",
            "invoice.deleted",
            "invoice.approval_requested",
            "invoice.approved",
            "invoice.rejected",
        ])
        // Inside the project delete transaction: clear `invoices.project_id` first.
        .project_delete("project.delete.bills", store::detach_project)
}

twb_core::export_types!(
    "bills",
    store::Invoice,
    store::Item,
    view::Row,
    view::Summary,
    view::Detail,
    view::LineView,
    view::OtherLine,
    view::TaxRowView,
    view::PublicBill,
    view::PublicLine,
    view::ListFilter,
    hours::BillEntry,
    hours::AddedHours,
    extras::NotLoggedRow,
    images::Image,
    step_one::Warning,
    step_one::ManualLine,
    step_one::ProjectChoice,
    step_one::StepOneView,
    step_one::StepOneInput,
    approve::Approval,
    approve::Stage,
    send::Link,
    send::SentMail,
    send::SendRequest,
    sent::SentCopy,
    status::StatusChange,
    draft::HeaderChange,
    draft::LineChange,
    draft::ItemInput,
    draft::Addable,
    create::NewLine,
    manage::FromWork,
    manage::WorkOptions,
    manage::Bulk,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "bills");
    }
}
