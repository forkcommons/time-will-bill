//! Area `apikeys`: REST API keys, their scopes and limits, idempotency keys, CORS, and the offline
//! API documentation at `/api/docs/` and `/api/openapi.json`.

pub mod api;
pub mod cors;
pub mod docs;
pub mod idempotency;
pub mod push;
pub mod rate_limit;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Permission, Setting};

pub fn area() -> Area {
    Area::new("apikeys")
        .api_hooks(twb_core::registry::ApiHooks {
            cors_allowed_origins: cors::allowed_origins,
            cors_preflight: cors::preflight,
            cors_origin_allowed: cors::origin_allowed,
            idempotency_key: idempotency::normalize_key,
            idempotency_begin: idempotency::begin_hook,
            idempotency_finish: idempotency::finish_hook,
            idempotency_abort: idempotency::abort_hook,
        })
        .routes(|r| {
            r.get(
                "/api/docs",
                Need::public("API documentation, readable without sign-in"),
                docs::page,
            )
            .get(
                "/api/docs/",
                Need::public("API documentation, readable without sign-in"),
                docs::page,
            )
            .get(
                "/api/docs/{*path}",
                Need::public("files of the API documentation page"),
                docs::page,
            )
            .get(
                "/api/openapi.json",
                Need::public("the OpenAPI text of this program"),
                docs::spec,
            )
            // Push notification subscriptions: old doors of the phone area, which has no crate.
            .get("/api/push/subscriptions", Need::signed_in(), push::list)
            .post("/api/push/subscribe", Need::signed_in(), push::subscribe)
            .post(
                "/api/push/unsubscribe",
                Need::signed_in(),
                push::unsubscribe,
            )
            .post(
                "/api/push/register-device",
                Need::signed_in(),
                push::register_device_session,
            )
            .post(
                "/api/v1/push/register-device",
                Need::signed_in().token("write:time_entries"),
                push::register_device_api,
            )
            .get(
                "/api/v1/api-tokens",
                Need::admin_or("manage_api_tokens").token("admin:all"),
                api::list,
            )
            .post(
                "/api/v1/api-tokens",
                Need::admin_or("manage_api_tokens").token("admin:all"),
                api::create,
            )
            .get(
                "/api/v1/api-tokens/scopes",
                Need::admin_or("manage_api_tokens").token("admin:all"),
                api::scopes,
            )
            .get(
                "/api/v1/api-tokens/expiring",
                Need::admin_or("manage_api_tokens").token("admin:all"),
                api::expiring,
            )
            .post(
                "/api/v1/api-tokens/{id}/toggle",
                Need::admin_or("manage_api_tokens").token("admin:all"),
                api::toggle,
            )
            .post(
                "/api/v1/api-tokens/{id}/revoke",
                Need::signed_in().token("admin:all"),
                api::revoke,
            )
            .post(
                "/api/v1/api-tokens/{id}/rotate",
                Need::signed_in().token("admin:all"),
                api::rotate,
            )
            .delete(
                "/api/v1/api-tokens/{id}",
                Need::admin_or("manage_api_tokens").token("admin:all"),
                api::delete,
            )
        })
        .permission(Permission {
            name: "manage_api_tokens",
            description: "Manage REST API tokens",
            category: "system",
            roles: &["admin"],
        })
        .settings(&[
            Setting::int(
                "api_token_default_expiry_days",
                "90",
                "Days an app sign-in token is valid (0: no expiry)",
            )
            .range(0, 3650)
            .public(),
            Setting::int(
                "api_token_rate_limit_per_minute",
                "100",
                "API calls per minute for each key",
            )
            .range(1, 100_000),
            Setting::int(
                "api_token_rate_limit_per_hour",
                "1000",
                "API calls per hour for each key",
            )
            .range(1, 1_000_000),
            Setting::text(
                "cors_allowed_origins",
                "",
                "Other web addresses that may call the API",
            )
            .changed_by("manage_settings"),
        ])
        .events(&[
            "api_token.created",
            "api_token.rotated",
            "api_token.revoked",
        ])
        .job(Job::every("idempotency_cleanup", 3600, |app| async move {
            app.write(idempotency::cleanup).await?;
            Ok(())
        }))
        .on_in_tx("user.purging", store::on_user_purging)
}

twb_core::export_types!(
    "apikeys",
    store::ApiTokenRow,
    api::ApiTokenInput,
    api::ApiTokenCreated,
    api::ScopesReply,
    api::ExpiringReply,
    rules::ScopeOption,
    twb_core::Page<store::ApiTokenRow>,
);
