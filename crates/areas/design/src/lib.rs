//! Area `design`: bill looks, saved templates and the free-placement PDF designer.

pub mod api;
pub mod default;
pub mod doc;
pub mod looks;
pub mod render;
pub mod store;
pub mod templates;

use twb_core::{Area, Money, Need, Setting};

const fn manage() -> Need {
    Need::perm("manage_settings").token("admin:all")
}

/// Keys of the bill design JSON: a layout has a page margin and price placeholders.
const DESIGN_MONEY: &[&str] = &["margin", "unit_price", "total_amount"];

pub fn area() -> Area {
    Area::new("design")
        .settings(&[
            Setting::choice(
                "invoice_look_preset",
                &["classic", "modern", "minimal", "warm"],
                "modern",
                "Bill look",
            ),
            Setting::text("invoice_look_accent", "", "Bill accent colour"),
            Setting::choice(
                "invoice_look_font",
                &["", "sans", "serif"],
                "",
                "Bill letter style",
            ),
            /* Legacy A4 fields of the old HTML/CSS editor, kept for the old database columns. */
            Setting::text("invoice_pdf_template_html", "", "Legacy A4 bill HTML"),
            Setting::text("invoice_pdf_template_css", "", "Legacy A4 bill CSS"),
            Setting::text("invoice_pdf_design_json", "", "Legacy A4 designer state"),
            Setting::bool(
                "bill_design_code_editor",
                false,
                "HTML template editor for administrators",
            ),
        ])
        .settings_page(
            "bill_design",
            &[
                "invoice_look_preset",
                "invoice_look_accent",
                "invoice_look_font",
                "invoice_pdf_template",
                "invoice_notes",
                "invoice_terms",
                "pdf_credit_line",
                "bill_design_code_editor",
            ],
        )
        .routes(|r| {
            r.get(
                "/api/v1/invoice-pdf-templates",
                manage(),
                api::list_pdf_templates,
            )
            .get(
                "/api/v1/invoice-pdf-templates/{page_size}",
                manage(),
                api::get_pdf_template,
            )
            .put(
                "/api/v1/invoice-pdf-templates/{page_size}",
                manage().takes(DESIGN_MONEY),
                api::save_pdf_template,
            )
            .get(
                "/api/v1/invoice-pdf-templates/{page_size}/default",
                manage(),
                api::default_pdf_template,
            )
            .get(
                "/api/v1/invoice-pdf-templates/{page_size}/export",
                manage(),
                api::export_pdf_template,
            )
            .post(
                "/api/v1/invoice-pdf-templates/{page_size}/import",
                manage(),
                api::import_pdf_template,
            )
            .post(
                "/api/v1/invoice-pdf-templates/{page_size}/preview",
                manage().takes(DESIGN_MONEY).file_money(Money::Prices),
                api::preview_pdf_template,
            )
            .post(
                "/api/v1/invoice-pdf-templates/{page_size}/reset",
                manage(),
                api::reset_pdf_template,
            )
            .post(
                "/api/v1/bill-design/preview",
                manage().file_money(Money::Prices),
                api::preview_look,
            )
            .get(
                "/api/v1/invoice-look-templates",
                manage(),
                api::list_look_templates,
            )
            .post(
                "/api/v1/invoice-look-templates",
                manage(),
                api::create_look_template,
            )
            .post(
                "/api/v1/invoice-look-templates/upload",
                manage(),
                api::upload_look_template,
            )
            .get(
                "/api/v1/invoice-look-templates/{id}",
                manage(),
                api::get_look_template,
            )
            .put(
                "/api/v1/invoice-look-templates/{id}",
                manage(),
                api::update_look_template,
            )
            .delete(
                "/api/v1/invoice-look-templates/{id}",
                manage(),
                api::delete_look_template,
            )
            .post(
                "/api/v1/invoice-look-templates/{id}/duplicate",
                manage(),
                api::duplicate_look_template,
            )
            .get(
                "/api/v1/invoice-look-templates/{id}/download",
                manage(),
                api::download_look_template,
            )
            .get(
                "/api/v1/invoice-look-templates/html-help",
                manage(),
                api::html_help,
            )
            .post(
                "/api/v1/invoice-look-templates/preview-html",
                manage(),
                api::preview_html_source,
            )
            .post(
                "/api/v1/invoice-look-templates/preview-pdf",
                manage().file_money(Money::Prices),
                api::preview_html_pdf,
            )
            .get(
                "/api/v1/invoice-look-templates/html-assets/{*path}",
                manage(),
                api::html_asset,
            )
            .post(
                "/api/v1/invoice-look-templates/builtin/{name}/duplicate",
                manage(),
                api::duplicate_builtin_template,
            )
            .get(
                "/api/v1/invoice-look-templates/builtin/{name}/download",
                manage(),
                api::download_builtin_template,
            )
            .get(
                "/api/v1/invoice-look-templates/builtin/{name}",
                manage(),
                api::view_builtin_template,
            )
        })
        // The bill design JSON has a page margin and price placeholders.
        .price_keys(&["unit_price", "total_amount"])
        .cost_keys(&["margin"])
        .bill_print(twb_core::BillPrintHook {
            freeze: std::sync::Arc::new(templates::freeze_value),
            render: std::sync::Arc::new(|app, id, size, as_sent| {
                Box::pin(async move {
                    let out = render::render_invoice(&app, id, &size, as_sent).await?;
                    Ok(twb_core::PrintedBill {
                        bytes: out.bytes,
                        number: out.number,
                        not_attached: out.not_attached,
                    })
                })
            }),
        })
}

twb_core::export_types!(
    "design",
    store::PdfTemplate,
    store::LookTemplate,
    store::LookConfig,
    store::LookTemplateInput,
    store::PdfTemplateInput,
    api::PdfTemplateList,
    api::PdfTemplateReply,
    api::LookTemplateList,
    api::LookTemplateReply,
    api::DesignPreviewInput,
    api::LookPreviewInput,
    api::HtmlVariable,
    api::BuiltinTemplateView,
    api::HtmlHelp,
    api::HtmlPreviewReply,
    api::HtmlSourceInput,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "design");
    }
}
