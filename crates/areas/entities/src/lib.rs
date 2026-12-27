//! Area `entities`: the Legal entities module (our billing entities, their payment accounts and
//! invoice number series) and the Client legal entities module (the legal entities a client is
//! billed through, "Bill to").
//!
//! Tables written: `billing_entities`, `payment_accounts`, `billing_entity_number_series`,
//! `billing_entity_number_counters`, `client_entities`. Other tables are read with SQL.

pub mod api;
pub mod forms;
pub mod numbering;
pub mod pdf;
pub mod rules;
pub mod store;

use twb_core::{Area, Money, Need};

const MANAGE: Need = Need::perm("manage_settings").module("billing_entities");
const CLIENT_ENTITIES: Need = Need::signed_in().module("client_entities");

pub fn area() -> Area {
    Area::new("entities")
        .routes(|r| {
            // Our legal entities and their payment accounts (old /admin/legal-entities...)
            r.get("/api/v1/legal-entities", MANAGE, api::list_entities)
                .post("/api/v1/legal-entities", MANAGE, api::create_entity)
                .get("/api/v1/legal-entities/templates", MANAGE, api::templates)
                .get("/api/v1/legal-entities/{id}", MANAGE, api::get_entity)
                .put("/api/v1/legal-entities/{id}", MANAGE, api::update_entity)
                .delete("/api/v1/legal-entities/{id}", MANAGE, api::delete_entity)
                .post(
                    "/api/v1/legal-entities/{id}/archive",
                    MANAGE,
                    api::archive_entity,
                )
                .get("/api/v1/legal-entities/{id}/logo", MANAGE, api::get_logo)
                .post("/api/v1/legal-entities/{id}/logo", MANAGE, api::upload_logo)
                .delete("/api/v1/legal-entities/{id}/logo", MANAGE, api::remove_logo)
                .get(
                    "/api/v1/legal-entities/{id}/preview-pdf",
                    MANAGE.file_money(Money::Prices),
                    api::preview_pdf,
                )
                .get(
                    "/api/v1/legal-entities/{entity_id}/accounts",
                    MANAGE,
                    api::list_accounts,
                )
                .post(
                    "/api/v1/legal-entities/{entity_id}/accounts",
                    MANAGE,
                    api::create_account,
                )
                .get(
                    "/api/v1/legal-entities/{entity_id}/accounts/{account_id}",
                    MANAGE,
                    api::get_account,
                )
                .put(
                    "/api/v1/legal-entities/{entity_id}/accounts/{account_id}",
                    MANAGE,
                    api::update_account,
                )
                .post(
                    "/api/v1/legal-entities/{entity_id}/accounts/{account_id}/archive",
                    MANAGE,
                    api::archive_account,
                )
                .delete(
                    "/api/v1/legal-entities/{entity_id}/accounts/{account_id}",
                    MANAGE,
                    api::delete_account,
                )
                .get(
                    "/api/v1/legal-entities/{entity_id}/series/choices",
                    MANAGE,
                    api::series_choices,
                )
                .post(
                    "/api/v1/legal-entities/{entity_id}/series",
                    MANAGE,
                    api::create_series,
                )
                .get(
                    "/api/v1/legal-entities/{entity_id}/series/{series_id}",
                    MANAGE,
                    api::get_series_form,
                )
                .put(
                    "/api/v1/legal-entities/{entity_id}/series/{series_id}",
                    MANAGE,
                    api::update_series,
                )
                .get(
                    "/api/v1/legal-entities/{entity_id}/number-preview",
                    Need::signed_in(),
                    api::number_preview,
                )
                // Client legal entities (old /clients/<id>/legal-entities...)
                .get(
                    "/api/v1/clients/{client_id}/legal-entities",
                    CLIENT_ENTITIES,
                    api::list_client_entities,
                )
                .post(
                    "/api/v1/clients/{client_id}/legal-entities",
                    CLIENT_ENTITIES,
                    api::create_client_entity,
                )
                .get(
                    "/api/v1/clients/{client_id}/legal-entities/new",
                    CLIENT_ENTITIES,
                    api::new_client_entity,
                )
                .get(
                    "/api/v1/clients/{client_id}/legal-entities/{entity_id}",
                    CLIENT_ENTITIES,
                    api::get_client_entity,
                )
                .put(
                    "/api/v1/clients/{client_id}/legal-entities/{entity_id}",
                    CLIENT_ENTITIES,
                    api::update_client_entity,
                )
                .post(
                    "/api/v1/clients/{client_id}/legal-entities/{entity_id}/archive",
                    CLIENT_ENTITIES,
                    api::archive_client_entity,
                )
                .delete(
                    "/api/v1/clients/{client_id}/legal-entities/{entity_id}",
                    CLIENT_ENTITIES,
                    api::delete_client_entity,
                )
        })
        .events(&[
            "billing_entity.created",
            "billing_entity.updated",
            "billing_entity.deleted",
            "payment_account.created",
            "payment_account.updated",
            "payment_account.deleted",
            "billing_entity_series.created",
            "billing_entity_series.updated",
            "client_entity.created",
            "client_entity.updated",
            "client_entity.deleted",
        ])
}

twb_core::export_types!(
    "entities",
    store::BillingEntity,
    store::SellerSnapshot,
    store::PaymentAccount,
    store::AccountView,
    store::ClientEntity,
    store::BuyerSnapshot,
    store::ClientEntityView,
    store::ClientRecord,
    store::Series,
    store::TemplateChoice,
    store::TemplateOptions,
    store::EntityListItem,
    forms::InvoiceRef,
    forms::PrintedRef,
    forms::EntityDefaults,
    forms::AccountChoice,
    forms::EntityFormData,
    forms::BillingFormContext,
    forms::EntityView,
    forms::ClientDetails,
    forms::ClientFormData,
    forms::ClientFormContext,
    numbering::HeldBy,
    numbering::NumberingResult,
    numbering::InvoiceNumber,
    numbering::NumberPreview,
    numbering::SeriesPreview,
    numbering::DraftNumberContext,
    numbering::CheckItem,
    numbering::AssignRow,
    numbering::AssignPreview,
    numbering::DefaultSeriesView,
    numbering::NumberingRow,
    numbering::NumberingContext,
    api::EntityInput,
    api::NumberingInput,
    api::EntityRecord,
    api::EntityBrief,
    api::AccountInputDto,
    api::AccountPage,
    api::AccountListReply,
    api::ClientChoice,
    api::ClientEntityChoice,
    api::SeriesFormData,
    api::SeriesInput,
    api::SeriesReply,
    api::ClientEntitiesReply,
    api::ClientEntityPage,
    api::ClientNewPage,
    api::ClientEntityReply,
    api::ClientEntityInputDto,
    twb_core::Page<store::EntityListItem>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "entities");
    }
}
