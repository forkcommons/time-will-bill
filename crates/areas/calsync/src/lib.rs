//! Area `calsync`: Google, Outlook (Microsoft Graph), CalDAV and ICS calendars.
//! Meetings found in a calendar become proposed hours that a person accepts (never twice). Time
//! entries and approved leave go to the calendar. Approved leave comes from `time_off_requests`.

pub mod api;
pub mod caldav;
pub mod google;
pub mod ical;
pub mod ics;
pub mod net;
pub mod outlook;
pub mod outlook_email;
pub mod rules;
pub mod store;
pub mod sync;
pub mod windows_zones;

use twb_core::{Area, Job, Need, Setting};

const GOOGLE_CALENDAR_CLIENT_ID: &str = "google_calendar_client_id";
const GOOGLE_CALENDAR_CLIENT_SECRET: &str = "google_calendar_client_secret";
const OUTLOOK_CALENDAR_CLIENT_ID: &str = "outlook_calendar_client_id";
const OUTLOOK_CALENDAR_CLIENT_SECRET: &str = "outlook_calendar_client_secret";
const OUTLOOK_CALENDAR_TENANT_ID: &str = "outlook_calendar_tenant_id";
const OUTLOOK_EMAIL_CLIENT_ID: &str = "outlook_email_client_id";
const OUTLOOK_EMAIL_CLIENT_SECRET: &str = "outlook_email_client_secret";

const SETTINGS: &[Setting] = &[
    Setting::text(
        GOOGLE_CALENDAR_CLIENT_ID,
        "",
        "Google Calendar OAuth client ID",
    ),
    Setting::secret(
        GOOGLE_CALENDAR_CLIENT_SECRET,
        "Google Calendar OAuth client secret",
    ),
    Setting::text(
        OUTLOOK_CALENDAR_CLIENT_ID,
        "",
        "Outlook Calendar OAuth client ID",
    ),
    Setting::secret(
        OUTLOOK_CALENDAR_CLIENT_SECRET,
        "Outlook Calendar OAuth client secret",
    ),
    Setting::text(
        OUTLOOK_CALENDAR_TENANT_ID,
        "",
        "Outlook tenant ID (empty for common)",
    ),
    Setting::text(OUTLOOK_EMAIL_CLIENT_ID, "", "Outlook email OAuth client ID"),
    Setting::secret(
        OUTLOOK_EMAIL_CLIENT_SECRET,
        "Outlook email OAuth client secret",
    ),
];

pub fn area() -> Area {
    Area::new("calsync")
        .module("calendar")
        .settings(SETTINGS)
        .settings_page(
            "calsync",
            &[
                GOOGLE_CALENDAR_CLIENT_ID,
                GOOGLE_CALENDAR_CLIENT_SECRET,
                OUTLOOK_CALENDAR_CLIENT_ID,
                OUTLOOK_CALENDAR_CLIENT_SECRET,
                OUTLOOK_CALENDAR_TENANT_ID,
                OUTLOOK_EMAIL_CLIENT_ID,
                OUTLOOK_EMAIL_CLIENT_SECRET,
            ],
        )
        .routes(|r| {
            r.get(
                "/api/v1/calendar-integrations",
                Need::signed_in().token("read:calendar"),
                api::list,
            )
            .get(
                "/api/v1/calendar-integrations/choices",
                Need::signed_in(),
                api::choices,
            )
            .post(
                "/api/v1/calendar-integrations/caldav",
                Need::signed_in().token("write:calendar"),
                api::save_caldav,
            )
            .post(
                "/api/v1/calendar-integrations/ics-feed",
                Need::signed_in().token("write:calendar"),
                api::save_ics_feed,
            )
            .post(
                "/api/v1/calendar-integrations/ics-file",
                Need::signed_in().token("write:calendar"),
                api::save_ics_file,
            )
            .get(
                "/api/v1/calendar-integrations/google/connect",
                Need::signed_in(),
                api::google_connect,
            )
            .get(
                "/api/v1/calendar-integrations/google/callback",
                Need::signed_in(),
                api::google_callback,
            )
            .get(
                "/api/v1/calendar-integrations/outlook/connect",
                Need::signed_in(),
                api::outlook_connect,
            )
            .get(
                "/api/v1/calendar-integrations/outlook/callback",
                Need::signed_in(),
                api::outlook_callback,
            )
            .get(
                "/api/v1/calendar-integrations/{id}",
                Need::signed_in().token("read:calendar"),
                api::get,
            )
            .put(
                "/api/v1/calendar-integrations/{id}",
                Need::signed_in().token("write:calendar"),
                api::update,
            )
            .delete(
                "/api/v1/calendar-integrations/{id}",
                Need::signed_in().token("write:calendar"),
                api::delete,
            )
            .post(
                "/api/v1/calendar-integrations/{id}/disconnect",
                Need::signed_in().token("write:calendar"),
                api::disconnect,
            )
            .post(
                "/api/v1/calendar-integrations/{id}/test",
                Need::signed_in(),
                api::test,
            )
            .get(
                "/api/v1/calendar-integrations/{id}/certificate",
                Need::admin_or("manage_settings"),
                api::certificate_preview,
            )
            .post(
                "/api/v1/calendar-integrations/{id}/trust-certificate",
                Need::admin_or("manage_settings"),
                api::trust_certificate,
            )
            .post(
                "/api/v1/calendar-integrations/{id}/sync",
                Need::signed_in().token("write:calendar"),
                api::sync_now,
            )
            .get(
                "/api/v1/calendar-proposals",
                Need::signed_in().token("read:calendar"),
                api::list_proposals,
            )
            .post(
                "/api/v1/calendar-proposals/accept-all",
                Need::signed_in().token("write:calendar"),
                api::accept_all,
            )
            .post(
                "/api/v1/calendar-proposals/{id}/accept",
                Need::signed_in().token("write:calendar"),
                api::accept_proposal,
            )
            .post(
                "/api/v1/calendar-proposals/{id}/dismiss",
                Need::signed_in().token("write:calendar"),
                api::dismiss_proposal,
            )
        })
        .job(Job::every(
            "sync_calendar_integrations",
            60,
            |app| async move { sync::sync_due_job(app).await },
        ))
        .events(&[
            "calsync.integration.created",
            "calsync.integration.updated",
            "calsync.integration.deleted",
            "calsync.synced",
            "calsync.proposal.created",
            "calsync.proposal.accepted",
            "calsync.proposal.dismissed",
        ])
}

twb_core::export_types!(
    "calsync",
    store::Integration,
    store::SyncSettings,
    store::SyncEvent,
    store::Proposal,
    store::ProposalStatus,
    store::AcceptedProposal,
    store::AcceptAllResult,
    sync::SyncResult,
    sync::TestResult,
    sync::TestCalendar,
    api::IntegrationDetail,
    api::Choices,
    api::ChoiceItem,
    twb_core::Page<store::Integration>,
    twb_core::Page<store::Proposal>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "calsync");
    }
}
