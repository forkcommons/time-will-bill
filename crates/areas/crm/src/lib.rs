//! Area `crm`: leads and deals, their activities, the pipeline forecast, the lead source
//! analytics, the synced email threads of a lead or deal, and the leaderboards of the
//! gamification module.
//!
//! Tables it writes: `leads`, `deals`, `lead_activities`, `deal_activities`, `leaderboards` and
//! `leaderboard_entries`. Clients, contacts and calendar events are made through
//! `twb_clients` and `twb_calendar`.

pub mod api;
pub mod gamification;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

const LEAD_READ: Need = Need::signed_in().token("read:leads").module("leads");
const LEAD_WRITE: Need = Need::signed_in().token("write:leads").module("leads");
const DEAL_READ: Need = Need::signed_in().token("read:deals").module("deals");
const DEAL_WRITE: Need = Need::signed_in().token("write:deals").module("deals");

pub fn area() -> Area {
    Area::new("crm")
        .routes(|r| {
            // Leads
            r.get("/api/v1/leads", LEAD_READ, api::list_leads)
                .post("/api/v1/leads", LEAD_WRITE, api::create_lead)
                .get(
                    "/api/v1/leads/analytics/sources",
                    LEAD_READ,
                    api::lead_sources,
                )
                .get("/api/v1/leads/{lead_id}", LEAD_READ, api::get_lead)
                .put("/api/v1/leads/{lead_id}", LEAD_WRITE, api::update_lead)
                .patch("/api/v1/leads/{lead_id}", LEAD_WRITE, api::update_lead)
                .delete("/api/v1/leads/{lead_id}", LEAD_WRITE, api::delete_lead)
                .get(
                    "/api/v1/leads/{lead_id}/activities",
                    LEAD_READ,
                    api::list_lead_activities,
                )
                .post(
                    "/api/v1/leads/{lead_id}/activities",
                    LEAD_WRITE,
                    api::create_lead_activity,
                )
                .get(
                    "/api/v1/leads/{lead_id}/email-threads",
                    LEAD_READ,
                    api::lead_email_threads,
                )
                .post(
                    "/api/v1/leads/{lead_id}/convert-to-client",
                    LEAD_WRITE,
                    api::convert_lead_to_client,
                )
                .post(
                    "/api/v1/leads/{lead_id}/convert-to-deal",
                    LEAD_WRITE,
                    api::convert_lead_to_deal,
                )
                .post(
                    "/api/v1/leads/{lead_id}/mark-lost",
                    LEAD_WRITE,
                    api::mark_lead_lost,
                )
                // Deals
                .get("/api/v1/deals", DEAL_READ, api::list_deals)
                .post("/api/v1/deals", DEAL_WRITE, api::create_deal)
                .get("/api/v1/deals/forecast", DEAL_READ, api::deal_forecast)
                .get("/api/v1/deals/pipeline", DEAL_READ, api::deal_pipeline)
                .get("/api/v1/deals/{deal_id}", DEAL_READ, api::get_deal)
                .put("/api/v1/deals/{deal_id}", DEAL_WRITE, api::update_deal)
                .patch("/api/v1/deals/{deal_id}", DEAL_WRITE, api::update_deal)
                .delete("/api/v1/deals/{deal_id}", DEAL_WRITE, api::delete_deal)
                .get(
                    "/api/v1/deals/{deal_id}/activities",
                    DEAL_READ,
                    api::list_deal_activities,
                )
                .post(
                    "/api/v1/deals/{deal_id}/activities",
                    DEAL_WRITE,
                    api::create_deal_activity,
                )
                .put("/api/v1/deals/{deal_id}/stage", DEAL_WRITE, api::deal_stage)
                .patch("/api/v1/deals/{deal_id}/stage", DEAL_WRITE, api::deal_stage)
                .post(
                    "/api/v1/deals/{deal_id}/close-won",
                    DEAL_WRITE,
                    api::deal_close_won,
                )
                .post(
                    "/api/v1/deals/{deal_id}/close-lost",
                    DEAL_WRITE,
                    api::deal_close_lost,
                )
                .get(
                    "/api/v1/deals/{deal_id}/email-threads",
                    DEAL_READ,
                    api::deal_email_threads,
                )
                // The old screen door of the deal form.
                .get(
                    "/api/deals/{deal_id}/contacts",
                    Need::signed_in().module("deals"),
                    api::deal_contacts,
                )
                .get(
                    "/api/v1/crm/options",
                    Need::signed_in().module("deals"),
                    api::crm_options,
                )
                // Leaderboards (module gamification)
                .get(
                    "/api/v1/gamification/leaderboard",
                    Need::signed_in().token("read:users").module("gamification"),
                    api::leaderboard,
                )
        })
        .settings(&[
            Setting::bool("ui_show_deals", true, "Show Deals in the menu").person(),
            Setting::bool("ui_show_leads", true, "Show Leads in the menu").person(),
        ])
        .settings_page("crm", &["ui_show_deals", "ui_show_leads"])
        .job(Job::daily(
            "recalculate_gamification_leaderboards",
            3,
            15,
            gamification::recalculate_job,
        ))
        .events(&[
            "lead.created",
            "lead.updated",
            "lead.deleted",
            "lead.converted",
            "lead_activity.created",
            "deal.created",
            "deal.updated",
            "deal.deleted",
            "deal.stage_changed",
            "deal_activity.created",
        ])
}

twb_core::export_types!(
    "crm",
    store::Lead,
    store::Deal,
    store::LeadActivity,
    store::DealActivity,
    store::EmailThread,
    store::LeadSourceRow,
    store::LeadSourceAnalytics,
    store::StageForecast,
    store::DealForecast,
    store::QuoteChoice,
    gamification::Leaderboard,
    gamification::LeaderboardUser,
    gamification::LeaderboardEntry,
    api::LeadList,
    api::DealList,
    api::Pagination,
    api::QuoteChoices,
    api::LeadInput,
    api::LeadChange,
    api::DealInput,
    api::DealChange,
    api::StageInput,
    api::CloseWonInput,
    api::CloseLostInput,
    twb_clients::store::Contact,
    twb_core::ListQuery,
);
