//! Area `webhooks`: outbound webhooks, their deliveries, retries and the screens' doors.
//! Tables: `webhooks`, `webhook_deliveries`.

pub mod api;
pub mod rules;
pub mod service;
pub mod store;

use twb_core::{Area, Job, Need, Permission};

pub fn area() -> Area {
    // The old `/api/v1/webhooks` doors asked for a token scope; the admin screens add the
    // `manage_webhooks` permission. A non-admin only sees and changes the own webhooks.
    const READ: Need = Need::signed_in().token("read:webhooks");
    const WRITE: Need = Need::signed_in().token("write:webhooks");
    Area::new("webhooks")
        .routes(|r| {
            r.get("/api/v1/webhooks", READ, api::list)
                .post("/api/v1/webhooks", WRITE, api::create)
                .get("/api/v1/webhooks/events", READ, api::events)
                .get("/api/v1/webhooks/{id}", READ, api::get)
                .put("/api/v1/webhooks/{id}", WRITE, api::update)
                .patch("/api/v1/webhooks/{id}", WRITE, api::update)
                .delete("/api/v1/webhooks/{id}", WRITE, api::delete)
                .get("/api/v1/webhooks/{id}/deliveries", READ, api::deliveries)
                .post("/api/v1/webhooks/{id}/test", WRITE, api::test)
        })
        .permission(Permission {
            name: "manage_webhooks",
            description: "Manage webhooks",
            category: "system",
            roles: &["admin"],
        })
        .job(Job::every("retry_failed_webhooks", 300, service::retry_job))
        .listen("*", service::on_event)
}

twb_core::export_types!(
    "webhooks",
    store::Webhook,
    store::WebhookDelivery,
    api::WebhookInput,
    api::WebhookCreated,
    api::EventsReply,
    twb_core::Page<store::Webhook>,
);
