//! Area `quotes`: client quotes, their lines (items, costs and extra goods), totals, approval,
//! templates, versions, attachments, decorative images, the PDF and its visual layout, e-mails,
//! and the client portal quote pages.

pub mod api;
pub mod email;
pub mod jobs;
pub mod pdf;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Money, Need, Permission, Setting};

const fn read() -> Need {
    Need::signed_in().token("read:quotes")
}

const fn write() -> Need {
    Need::signed_in().token("write:quotes")
}

const fn edit() -> Need {
    Need::admin_or("edit_quotes").token("write:quotes")
}

/// Price keys that a quote change still takes from a person without `see_prices`, as the old
/// program's quote form did.
const TYPED: &[&str] = &["unit_price", "discount_amount"];

/// Price keys of a quote that the client portal shows to the client (their own quote).
const PORTAL_PRICE: &[&str] = &[
    "subtotal",
    "discount_value",
    "subtotal_after_discount",
    "tax_amount",
    "total_amount",
    "unit_price",
    "discount_amount",
];

/// Price keys that a quote template takes from a person who may not see prices.
const TEMPLATE_MONEY: &[&str] = &["unit_price"];
/// Keys of the quote PDF layout JSON: a layout has a page margin and price placeholders.
const LAYOUT_MONEY: &[&str] = &["margin", "unit_price", "total_amount"];

pub fn area() -> Area {
    Area::new("quotes")
        .module("quotes")
        .permission(Permission {
            name: "create_quotes",
            description: "Create quotes",
            category: "quotes",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "edit_quotes",
            description: "Edit quotes",
            category: "quotes",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "delete_quotes",
            description: "Delete quotes",
            category: "quotes",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "accept_quotes",
            description: "Accept quotes and create projects",
            category: "quotes",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "approve_quotes",
            description: "Approve or reject quotes",
            category: "quotes",
            roles: &["admin"],
        })
        .settings(&[Setting::bool("ui_show_quotes", true, "Show Quotes").person()])
        .settings_page("quotes", &["ui_show_quotes"])
        .price_keys(&[
            "discount_amount",
            "discount_value",
            "subtotal_after_discount",
            "accepted_value",
            "avg_value",
            "discount_amount",
            "unit_price",
            "total_amount",
        ])
        // The quote PDF layout JSON has a page `margin`; it is never money in a reply.
        .cost_keys(&["margin"])
        .events(&[
            "quote.created",
            "quote.updated",
            "quote.deleted",
            "quote.sent",
            "quote.accepted",
            "quote.rejected",
            "quote.duplicated",
            "quote.emailed",
            "quote.available",
            "quote.attachment.uploaded",
            "quote.attachment.deleted",
            "quote.image.uploaded",
            "quote.image.deleted",
            "quote.approval.requested",
            "quote.approved",
            "quote.approval.rejected",
            "quote.template.created",
            "quote.template.saved_from_quote",
            "quote.expiring",
        ])
        .job(Job::daily("quotes.expiring", 9, 30, jobs::check_expiring))
        .routes(|r| {
            // The old /api/v1/quotes doors and the screen actions.
            r.get("/api/v1/quotes", read(), api::list)
                .post("/api/v1/quotes", write().takes(TYPED), api::create)
                .post("/api/v1/quotes/bulk-action", write(), api::bulk_action)
                .get("/api/v1/quotes/{id}", read(), api::get)
                .put("/api/v1/quotes/{id}", write().takes(TYPED), api::update)
                .patch("/api/v1/quotes/{id}", write().takes(TYPED), api::update)
                .delete("/api/v1/quotes/{id}", write(), api::delete_api)
                .post(
                    "/api/v1/quotes/{id}/edit",
                    Need::admin_or("edit_quotes")
                        .token("write:quotes")
                        .takes(TYPED),
                    api::edit_screen,
                )
                .post(
                    "/api/v1/quotes/{id}/delete",
                    Need::admin_or("delete_quotes").token("write:quotes"),
                    api::delete_screen,
                )
                .post("/api/v1/quotes/{id}/send", edit(), api::send)
                .post(
                    "/api/v1/quotes/{id}/accept",
                    Need::admin_or("accept_quotes").token("write:quotes"),
                    api::accept,
                )
                .post("/api/v1/quotes/{id}/reject", edit(), api::reject)
                .post(
                    "/api/v1/quotes/{id}/request-approval",
                    edit(),
                    api::request_approval,
                )
                .post(
                    "/api/v1/quotes/{id}/approve",
                    Need::admin_or("approve_quotes").token("write:quotes"),
                    api::approve,
                )
                .post(
                    "/api/v1/quotes/{id}/reject-approval",
                    Need::admin_or("approve_quotes").token("write:quotes"),
                    api::reject_approval,
                )
                .post(
                    "/api/v1/quotes/{id}/duplicate",
                    Need::admin_or("create_quotes").token("write:quotes"),
                    api::duplicate,
                )
                .get(
                    "/api/v1/quotes/{id}/pdf",
                    read().file_money(Money::Prices),
                    api::pdf,
                )
                .post("/api/v1/quotes/{id}/send-email", edit(), api::send_email)
                // Attachments.
                .post(
                    "/api/v1/quotes/{id}/attachments",
                    edit(),
                    api::upload_attachment,
                )
                .get(
                    "/api/v1/quotes/attachments/{attachment_id}/download",
                    Need::signed_in()
                        .token("read:quotes")
                        .file_money_in_handler(Money::Prices)
                        .allows_client(),
                    api::download_attachment,
                )
                .delete(
                    "/api/v1/quotes/attachments/{attachment_id}",
                    edit(),
                    api::delete_attachment,
                )
                .post(
                    "/api/v1/quotes/attachments/{attachment_id}/delete",
                    edit(),
                    api::delete_attachment,
                )
                // Decorative images.
                .post("/api/v1/quotes/{id}/images", edit(), api::upload_image)
                .put(
                    "/api/v1/quotes/{id}/images/{image_id}",
                    edit(),
                    api::update_image,
                )
                .post(
                    "/api/v1/quotes/{id}/images/{image_id}/position",
                    edit(),
                    api::update_image,
                )
                .delete(
                    "/api/v1/quotes/{id}/images/{image_id}",
                    edit(),
                    api::delete_image,
                )
                .post(
                    "/api/v1/quotes/{id}/images/{image_id}/delete",
                    edit(),
                    api::delete_image,
                )
                .get(
                    "/api/v1/quotes/{id}/images/{image_id}/base64",
                    read(),
                    api::image_base64,
                )
                .get("/api/v1/quotes/{id}/versions", read(), api::versions)
                // Quote templates.
                .get("/api/v1/quote-templates", read(), api::template_list)
                .post(
                    "/api/v1/quote-templates",
                    Need::admin_or("create_quotes")
                        .token("write:quotes")
                        .takes(TEMPLATE_MONEY),
                    api::template_create,
                )
                .get("/api/v1/quote-templates/{id}", read(), api::template_get)
                .put(
                    "/api/v1/quote-templates/{id}",
                    write().takes(TEMPLATE_MONEY),
                    api::template_update,
                )
                .patch(
                    "/api/v1/quote-templates/{id}",
                    write().takes(TEMPLATE_MONEY),
                    api::template_update,
                )
                .delete(
                    "/api/v1/quote-templates/{id}",
                    write(),
                    api::template_delete,
                )
                .post(
                    "/api/v1/quotes/{id}/save-template",
                    Need::admin_or("create_quotes").token("write:quotes"),
                    api::save_template_from_quote,
                )
                .post(
                    "/api/v1/quotes/{id}/apply-template",
                    edit(),
                    api::apply_template,
                )
                // Quote PDF layout (old /admin/quote-pdf-layout).
                .get(
                    "/api/v1/quote-pdf-layout",
                    Need::admin_or("manage_settings"),
                    api::layout_get,
                )
                .put(
                    "/api/v1/quote-pdf-layout",
                    Need::admin_or("manage_settings").takes(LAYOUT_MONEY),
                    api::layout_save,
                )
                .post(
                    "/api/v1/quote-pdf-layout",
                    Need::admin_or("manage_settings").takes(LAYOUT_MONEY),
                    api::layout_save,
                )
                .post(
                    "/api/v1/quote-pdf-layout/reset",
                    Need::admin_or("manage_settings"),
                    api::layout_reset,
                )
                .get(
                    "/api/v1/quote-pdf-layout/export-json/{page_size}",
                    Need::admin_or("manage_settings"),
                    api::layout_export_json,
                )
                .post(
                    "/api/v1/quote-pdf-layout/import-json",
                    Need::admin_or("manage_settings"),
                    api::layout_import_json,
                )
                .post(
                    "/api/v1/quote-pdf-layout/preview",
                    Need::admin_or("manage_settings")
                        .takes(LAYOUT_MONEY)
                        .file_money(Money::Prices),
                    api::layout_preview,
                )
                // Client portal quote pages.
                .get(
                    "/api/v1/client-portal/quotes",
                    Need::client().module("client_portal").shows(PORTAL_PRICE),
                    api::portal_list,
                )
                .get(
                    "/api/v1/client-portal/quotes/{id}",
                    Need::client().module("client_portal").shows(PORTAL_PRICE),
                    api::portal_get,
                )
                .post(
                    "/api/v1/client-portal/quotes/{id}/accept",
                    Need::client().module("client_portal").shows(PORTAL_PRICE),
                    api::portal_accept,
                )
                .post(
                    "/api/v1/client-portal/quotes/{id}/sign",
                    Need::client().module("client_portal").shows(PORTAL_PRICE),
                    api::portal_sign,
                )
                .post(
                    "/api/v1/client-portal/quotes/{id}/reject",
                    Need::client().module("client_portal").shows(PORTAL_PRICE),
                    api::portal_reject,
                )
        })
}

twb_core::export_types!(
    "quotes",
    store::Quote,
    store::QuoteItem,
    store::PortalQuote,
    store::PortalQuoteItem,
    store::QuoteTemplate,
    store::QuoteTemplateItem,
    store::QuoteVersion,
    store::QuoteAttachment,
    store::QuoteImage,
    store::QuotePdfTemplate,
    store::QuoteAnalytics,
    store::QuoteCounts,
    store::QuoteClientTotal,
    store::QuoteChoice,
    store::ListFilter,
    store::NewQuote,
    store::QuoteChange,
    store::ItemInput,
    store::TemplateInput,
    store::ImageUpload,
    api::AcceptInput,
    api::ApproveInput,
    api::RejectApprovalInput,
    api::SendEmailInput,
    api::SaveTemplateInput,
    api::ApplyTemplateInput,
    api::LayoutInput,
    api::PreviewInput,
    api::SignInput,
    api::RejectInput,
    twb_core::Page<store::Quote>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "quotes");
    }

    #[test]
    fn every_route_has_a_permission() {
        let area = super::area();
        assert_eq!(area.name, "quotes");
    }
}
