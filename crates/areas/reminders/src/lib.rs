//! Area `reminders`: invoice reminder policies, overdue invoices, and the reminder jobs
//! (`check_overdue_invoices`, `smart_reminder_push`).

pub mod api;
pub mod jobs;
pub mod outside;
pub mod push;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

pub fn area() -> Area {
    Area::new("reminders")
        .settings(&[
            Setting::bool(
                "notification_overdue_invoices",
                true,
                "Email me when an invoice is overdue",
            )
            .person(),
            Setting::text(
                "reminder_to_log_time",
                "",
                "Time of the reminder to log time",
            )
            .person(),
            Setting::text(
                "vapid_public_key",
                "",
                "Public key for browser push notifications",
            ),
            Setting::secret(
                "vapid_private_key",
                "Private key for browser push notifications",
            ),
            Setting::text(
                "vapid_contact_email",
                "",
                "Contact e-mail of browser push notifications",
            ),
        ])
        .settings_page(
            "reminders",
            &["notification_overdue_invoices", "reminder_to_log_time"],
        )
        .settings_page(
            "reminders_push",
            &[
                "vapid_public_key",
                "vapid_private_key",
                "vapid_contact_email",
            ],
        )
        .routes(|r| {
            r.get("/api/v1/reminder-policies", Need::admin(), api::list)
                .post("/api/v1/reminder-policies", Need::admin(), api::create)
                .get("/api/v1/reminder-policies/{id}", Need::admin(), api::get)
                .put("/api/v1/reminder-policies/{id}", Need::admin(), api::update)
                .patch("/api/v1/reminder-policies/{id}", Need::admin(), api::update)
                .delete("/api/v1/reminder-policies/{id}", Need::admin(), api::delete)
        })
        .job(Job::daily(
            "check_overdue_invoices",
            9,
            0,
            jobs::check_overdue,
        ))
        .job(Job::every(
            "smart_reminder_push",
            900,
            jobs::smart_reminder_push,
        ))
        .events(&[
            "reminder_policy.created",
            "reminder_policy.updated",
            "reminder_policy.deleted",
        ])
}

twb_core::export_types!("reminders", store::Policy, store::PolicyLevel,);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "reminders");
    }
}
