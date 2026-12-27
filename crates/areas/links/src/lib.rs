//! Area `links`: QuickBooks, Xero, payroll and other links.
//! Integrations (connect, test, sync, faults, disconnect, field mapping), OAuth, webhooks,
//! ActivityWatch, payroll export templates and payroll push.
//! Old code: `app/integrations/*.py`, `app/routes/integrations.py`,
//! `app/routes/integrations_webhooks.py`, `app/services/integration_service.py`.

pub mod activitywatch;
pub mod api;
pub mod chatcmd;
pub mod dexxter;
pub mod email;
pub mod github;
pub mod payroll;
pub mod providers;
pub mod slack;
pub mod store;
pub mod sync;
pub mod teams_auth;
pub mod webhooks;
pub mod zapier;

use twb_core::{App, Area, Event, Job, Money, Need, Permission, Result, Setting};

const OFFICE: &[Setting] = &[
    Setting::text("asana_client_id", "", "Asana OAuth client ID"),
    Setting::secret("asana_client_secret", "Asana OAuth client secret"),
    Setting::text("github_client_id", "", "GitHub OAuth client ID"),
    Setting::secret("github_client_secret", "GitHub OAuth client secret"),
    Setting::text("gitlab_client_id", "", "GitLab OAuth client ID"),
    Setting::secret("gitlab_client_secret", "GitLab OAuth client secret"),
    Setting::text(
        "gitlab_instance_url",
        "https://gitlab.com",
        "GitLab instance URL",
    ),
    Setting::text("jira_client_id", "", "Jira OAuth client ID"),
    Setting::secret("jira_client_secret", "Jira OAuth client secret"),
    Setting::text(
        "microsoft_teams_client_id",
        "",
        "Microsoft Teams OAuth client ID",
    ),
    Setting::secret(
        "microsoft_teams_client_secret",
        "Microsoft Teams OAuth client secret",
    ),
    Setting::text(
        "microsoft_teams_tenant_id",
        "",
        "Microsoft Teams tenant ID (empty for common)",
    ),
    Setting::text("quickbooks_client_id", "", "QuickBooks OAuth client ID"),
    Setting::secret("quickbooks_client_secret", "QuickBooks OAuth client secret"),
    Setting::text("slack_client_id", "", "Slack OAuth client ID"),
    Setting::secret("slack_client_secret", "Slack OAuth client secret"),
    Setting::text("trello_api_key", "", "Trello API key"),
    Setting::secret("trello_api_secret", "Trello API secret"),
    Setting::text("xero_client_id", "", "Xero OAuth client ID"),
    Setting::secret("xero_client_secret", "Xero OAuth client secret"),
    Setting::text("sage_client_id", "", "Sage OAuth client ID"),
    Setting::secret("sage_client_secret", "Sage OAuth client secret"),
    Setting::text("gusto_client_id", "", "Gusto OAuth client ID"),
    Setting::secret("gusto_client_secret", "Gusto OAuth client secret"),
    Setting::text("adp_client_id", "", "ADP OAuth client ID"),
    Setting::secret("adp_client_secret", "ADP OAuth client secret"),
    Setting::text("gmail_client_id", "", "Gmail OAuth client ID"),
    Setting::secret("gmail_client_secret", "Gmail OAuth client secret"),
    Setting::text(
        "integration_import_client_name",
        "Integration imports",
        "Client for projects imported by integrations",
    ),
    Setting::text(
        "integration_sync_user_id",
        "",
        "User who owns rows imported by global integrations (empty: first admin)",
    ),
];

const PAGE_KEYS: &[&str] = &[
    "asana_client_id",
    "asana_client_secret",
    "github_client_id",
    "github_client_secret",
    "gitlab_client_id",
    "gitlab_client_secret",
    "gitlab_instance_url",
    "jira_client_id",
    "jira_client_secret",
    "microsoft_teams_client_id",
    "microsoft_teams_client_secret",
    "microsoft_teams_tenant_id",
    "quickbooks_client_id",
    "quickbooks_client_secret",
    "slack_client_id",
    "slack_client_secret",
    "trello_api_key",
    "trello_api_secret",
    "xero_client_id",
    "xero_client_secret",
    "sage_client_id",
    "sage_client_secret",
    "gusto_client_id",
    "gusto_client_secret",
    "adp_client_id",
    "adp_client_secret",
    "gmail_client_id",
    "gmail_client_secret",
    "integration_import_client_name",
    "integration_sync_user_id",
    "allow_private_addresses",
];

fn admin_need() -> Need {
    Need::admin_or("manage_integrations")
}

fn signed() -> Need {
    Need::signed_in().module("integrations")
}

pub fn area() -> Area {
    Area::new("links")
        .settings(OFFICE)
        .settings(&[Setting::bool(
            "ui_show_integrations",
            true,
            "Show Integrations in the menu",
        )
        .person()])
        .settings_page("links", PAGE_KEYS)
        .settings_page("links_personal", &["ui_show_integrations"])
        .permission(Permission {
            name: "manage_integrations",
            description: "Manage integrations and payroll export settings",
            category: "system",
            roles: &["admin"],
        })
        .routes(|r| {
            r.get("/api/v1/integrations", signed(), api::list)
                .get(
                    "/api/v1/integrations/providers",
                    signed(),
                    api::provider_list,
                )
                .get("/api/v1/integrations/health", admin_need(), api::health)
                .get(
                    "/api/v1/integrations/sync-errors",
                    admin_need(),
                    api::sync_errors,
                )
                .post(
                    "/api/v1/integrations/sync-errors/{id}/resolve",
                    admin_need(),
                    api::resolve_sync_error,
                )
                .post(
                    "/api/v1/integrations/sync-errors/{id}/retry",
                    admin_need(),
                    api::retry_sync_error,
                )
                // ActivityWatch doors (before the numeric id routes; the static part wins).
                .get(
                    "/api/v1/integrations/activitywatch/setup",
                    Need::signed_in(),
                    api::aw_setup_get,
                )
                .post(
                    "/api/v1/integrations/activitywatch/setup",
                    Need::signed_in(),
                    api::aw_setup_save,
                )
                .get(
                    "/api/v1/integrations/activitywatch/rules",
                    Need::signed_in(),
                    api::aw_rules_list,
                )
                .post(
                    "/api/v1/integrations/activitywatch/rules",
                    Need::signed_in(),
                    api::aw_rules_create,
                )
                .post(
                    "/api/v1/integrations/activitywatch/rules/{id}/delete",
                    Need::signed_in(),
                    api::aw_rules_delete,
                )
                .get(
                    "/api/v1/integrations/activitywatch/inbox",
                    Need::signed_in(),
                    api::aw_inbox,
                )
                .post(
                    "/api/v1/integrations/activitywatch/inbox/{id}/approve",
                    Need::signed_in(),
                    api::aw_inbox_approve,
                )
                .post(
                    "/api/v1/integrations/activitywatch/inbox/{id}/discard",
                    Need::signed_in(),
                    api::aw_inbox_discard,
                )
                .get("/api/v1/integrations/{id}", signed(), api::get)
                .delete(
                    "/api/v1/integrations/{id}",
                    signed(),
                    api::delete_integration,
                )
                .post(
                    "/api/v1/integrations/{id}/test",
                    signed(),
                    api::test_integration,
                )
                .post(
                    "/api/v1/integrations/{id}/sync",
                    signed(),
                    api::sync_integration,
                )
                .post(
                    "/api/v1/integrations/{id}/reset",
                    signed(),
                    api::reset_integration,
                )
                .post(
                    "/api/v1/integrations/{id}/delete",
                    signed(),
                    api::delete_integration,
                )
                .get(
                    "/api/v1/integrations/{id}/export/download",
                    signed().file_money(Money::Prices),
                    api::download_export,
                )
                .get("/api/v1/integrations/{id}/connect", signed(), api::connect)
                .get(
                    "/api/v1/integrations/{id}/callback",
                    Need::signed_in(),
                    api::callback,
                )
                .get(
                    "/api/v1/integrations/{id}/manage",
                    signed(),
                    api::manage_get,
                )
                .post(
                    "/api/v1/integrations/{id}/manage",
                    signed(),
                    api::manage_save,
                )
                .get(
                    "/api/v1/integrations/{id}/wizard",
                    signed(),
                    api::manage_get,
                )
                .post(
                    "/api/v1/integrations/{id}/wizard",
                    signed(),
                    api::wizard_save,
                )
                .post(
                    "/api/v1/integrations/{id}/wizard/test-connection",
                    Need::signed_in(),
                    api::wizard_test,
                )
                .post(
                    "/api/integrations/{id}/wizard/test-connection",
                    Need::signed_in(),
                    api::wizard_test,
                )
                .post(
                    "/api/v1/integrations/{id}/webhook",
                    Need::public("incoming webhook, signature verified by the connector"),
                    api::provider_webhook,
                )
                .post(
                    "/integrations/{id}/webhook",
                    Need::public("incoming webhook, signature verified by the connector"),
                    api::provider_webhook,
                )
                // GitHub PAT connector (old exact paths).
                .get(
                    "/api/integrations/github/status",
                    Need::signed_in(),
                    api::github_status,
                )
                .post(
                    "/api/integrations/github/config",
                    Need::signed_in(),
                    api::github_save_config,
                )
                .post(
                    "/api/integrations/github/sync",
                    Need::signed_in(),
                    api::github_sync,
                )
                .post(
                    "/api/integrations/github/test",
                    Need::signed_in(),
                    api::github_test,
                )
                .post(
                    "/api/integrations/github/webhook",
                    Need::public("GitHub webhook delivery, signature-verified"),
                    api::github_connector_webhook,
                )
                // Slack bot connector (old exact paths).
                .get(
                    "/api/integrations/slack/status",
                    Need::signed_in(),
                    api::slack_status,
                )
                .post(
                    "/api/integrations/slack/config",
                    Need::signed_in(),
                    api::slack_save_config,
                )
                .post(
                    "/api/integrations/slack/test",
                    Need::signed_in(),
                    api::slack_test,
                )
                .post(
                    "/api/integrations/slack/events",
                    Need::public("Slack events and slash commands, signature-verified"),
                    api::slack_events,
                )
                .post(
                    "/api/integrations/teams/bot/messages",
                    Need::public("Microsoft Teams bot messages"),
                    api::teams_bot_messages,
                )
                .get(
                    "/api/integrations/activitywatch/buckets",
                    Need::signed_in(),
                    api::aw_buckets,
                )
                // Payroll export templates and payroll push.
                .get(
                    "/api/v1/payroll-templates",
                    Need::signed_in(),
                    api::payroll_templates_list,
                )
                .post(
                    "/api/v1/payroll-templates",
                    admin_need(),
                    api::payroll_templates_create,
                )
                .put(
                    "/api/v1/payroll-templates/{id}",
                    admin_need(),
                    api::payroll_templates_edit,
                )
                .post(
                    "/api/v1/payroll-templates/{id}/edit",
                    admin_need(),
                    api::payroll_templates_edit,
                )
                .delete(
                    "/api/v1/payroll-templates/{id}",
                    admin_need(),
                    api::payroll_templates_delete,
                )
                .post(
                    "/api/v1/payroll-templates/{id}/delete",
                    admin_need(),
                    api::payroll_templates_delete,
                )
                .post("/api/v1/payroll-sync", admin_need(), api::payroll_sync)
                .get("/api/v1/payroll-sync/logs", admin_need(), api::payroll_logs)
                // Zapier app doors: REST hooks, samples, polling, choices, test and actions.
                .get(
                    "/api/v1/zapier/test",
                    Need::signed_in().token("read:clients"),
                    zapier::test,
                )
                .post(
                    "/api/v1/zapier/hooks",
                    Need::signed_in().token("read:clients"),
                    zapier::subscribe_door,
                )
                .delete(
                    "/api/v1/zapier/hooks/{id}",
                    Need::signed_in().token("read:clients"),
                    zapier::unsubscribe_door,
                )
                .get(
                    "/api/v1/zapier/triggers/new_bill/sample",
                    Need::signed_in().token("read:invoices"),
                    zapier::sample_new_bill,
                )
                .get(
                    "/api/v1/zapier/triggers/new_bill/poll",
                    Need::signed_in().token("read:invoices"),
                    zapier::poll_new_bill,
                )
                .get(
                    "/api/v1/zapier/triggers/bill_paid/sample",
                    Need::signed_in().token("read:invoices"),
                    zapier::sample_bill_paid,
                )
                .get(
                    "/api/v1/zapier/triggers/bill_paid/poll",
                    Need::signed_in().token("read:invoices"),
                    zapier::poll_bill_paid,
                )
                .get(
                    "/api/v1/zapier/triggers/new_client/sample",
                    Need::signed_in().token("read:clients"),
                    zapier::sample_new_client,
                )
                .get(
                    "/api/v1/zapier/triggers/new_client/poll",
                    Need::signed_in().token("read:clients"),
                    zapier::poll_new_client,
                )
                .get(
                    "/api/v1/zapier/triggers/new_hours/sample",
                    Need::signed_in().token("read:time_entries"),
                    zapier::sample_new_hours,
                )
                .get(
                    "/api/v1/zapier/triggers/new_hours/poll",
                    Need::signed_in().token("read:time_entries"),
                    zapier::poll_new_hours,
                )
                .get(
                    "/api/v1/zapier/choices/clients",
                    Need::signed_in().token("read:clients"),
                    zapier::choices_clients,
                )
                .get(
                    "/api/v1/zapier/choices/projects",
                    Need::signed_in().token("read:projects"),
                    zapier::choices_projects,
                )
                .get(
                    "/api/v1/zapier/choices/tasks",
                    Need::signed_in().token("read:tasks"),
                    zapier::choices_tasks,
                )
                .post(
                    "/api/v1/zapier/actions/time-entries",
                    Need::signed_in().token("write:time_entries"),
                    zapier::create_hours_action,
                )
                .post(
                    "/api/v1/zapier/actions/clients",
                    Need::signed_in().token("write:clients"),
                    zapier::create_client_action,
                )
                .post(
                    "/api/v1/zapier/actions/tasks",
                    Need::signed_in().token("write:tasks"),
                    zapier::create_task_action,
                )
        })
        .events(&[
            "integration.created",
            "integration.updated",
            "integration.deleted",
            "integration.synced",
            "integration.error",
        ])
        .job(Job::every("sync_integrations", 3600, sync_integrations))
        .job(Job::every(
            "post_slack_daily_summaries",
            1800,
            slack::post_daily_summaries,
        ))
        .job(Job::every("sync_email_threads", 1800, api::run_email_sync))
        .listen("time_entry.started", slack::on_event)
        .listen("time_entry.stopped", slack::on_event)
        .listen("invoice.sent", on_billing_event)
        .listen("invoice.paid", on_billing_event)
        .listen("invoice.updated", on_billing_event)
        .listen("expense.approved", on_billing_event)
        .listen("invoice.created", zapier::on_event)
        .listen("invoice.paid", zapier::on_event)
        .listen("client.created", zapier::on_event)
        .listen("time_entry.created", zapier::on_event)
        .on_in_tx(
            "integration.slack_attendance.ensure",
            store::on_slack_attendance_ensure,
        )
        .on_in_tx(
            "integration.slack_attendance.save",
            store::on_slack_attendance_save,
        )
        .listen("time_entry.stopped", zapier::on_event)
}

/// The hourly job that syncs integrations with `auto_sync` (old `sync_integrations`).
async fn sync_integrations(app: App) -> Result<()> {
    let ids: Vec<i64> = app
        .read(|r| {
            let mut q = r.prepare("SELECT id FROM integrations WHERE is_active = 1 ORDER BY id")?;
            let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await?;
    for id in ids {
        if app.stopping() {
            break;
        }
        let Some(integration) = app.read(move |r| store::find_opened(r, id)).await? else {
            continue;
        };
        let config = &integration.config;
        if !sync::flag(config, "auto_sync", false) {
            continue;
        }
        let interval = config.get("sync_interval");
        let now = app.now();
        let string_interval = match interval {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) => s.trim().to_owned(),
            _ => "manual".to_owned(),
        };
        if string_interval == "manual" || string_interval.is_empty() {
            continue;
        }
        let last_scheduled = config
            .get("last_scheduled_sync_at")
            .and_then(Value::as_str)
            .and_then(|t| twb_core::Instant::parse(t).ok());
        if let Ok(minutes) = string_interval.parse::<i64>() {
            if let Some(last) = last_scheduled
                && now.seconds_since(last) < minutes.max(1) * 60
            {
                continue;
            }
        } else if string_interval == "daily" {
            if now.chrono().format("%H").to_string() != "02" {
                continue;
            }
        } else if string_interval == "hourly" {
            if let Some(last) = last_scheduled
                && now.seconds_since(last) < 3600
            {
                continue;
            }
        } else if string_interval == "weekly" {
            if let Some(last) = last_scheduled
                && now.seconds_since(last) < 7 * 86_400
            {
                continue;
            }
        } else {
            continue;
        }
        let result = sync::run(&app, &integration, "incremental").await;
        let result_c = result.clone();
        app.write(move |tx| {
            store::finish_sync(tx, id, &result_c, "scheduled")?;
            if result_c.success {
                let current = store::find_opened(tx, id)?;
                if let Some(current) = current {
                    let mut cfg = current.config.clone();
                    if let Some(map) = cfg.as_object_mut() {
                        map.insert(
                            "last_scheduled_sync_at".to_owned(),
                            Value::String(now.to_string()),
                        );
                        store::save_config(tx, id, &cfg)?;
                    }
                }
            }
            Ok(())
        })
        .await?;
    }
    Ok(())
}

/// Invoice and expense events push to QuickBooks / Xero when `auto_sync` is on (old
/// `integration_sync_hooks.py`).
async fn on_billing_event(app: App, event: Event) -> Result<()> {
    let invoices = matches!(
        event.name.as_str(),
        "invoice.sent" | "invoice.paid" | "invoice.updated"
    );
    let expenses = event.name == "expense.approved";
    if !invoices && !expenses {
        return Ok(());
    }
    for provider in ["quickbooks", "xero"] {
        let integration = app.read(move |r| store::active_global(r, provider)).await?;
        let Some(integration) = integration else {
            continue;
        };
        if !sync::flag(&integration.config, "auto_sync", false) {
            continue;
        }
        if !sync::export_enabled(&integration.config, provider) {
            continue;
        }
        let wanted = if invoices {
            sync::should_sync_invoices(&integration.config, "incremental")
        } else {
            sync::should_sync_expenses(&integration.config, "incremental")
        };
        if !wanted {
            continue;
        }
        let result = sync::run(&app, &integration, "incremental").await;
        if !result.success || !result.errors.is_empty() {
            return Err(twb_core::Error::internal(format!(
                "{provider} sync after a billing event failed: {}",
                if result.errors.is_empty() {
                    result.message
                } else {
                    result.errors.join("; ")
                }
            )));
        }
    }
    Ok(())
}

use twb_core::serde_json::Value;

twb_core::export_types!(
    "links",
    store::Integration,
    store::IntegrationEvent,
    store::CredentialInfo,
    store::IntegrationSyncError,
    providers::ConfigField,
    providers::ConfigOption,
    providers::ConfigSection,
    providers::ConfigSchema,
    providers::ProviderSummary,
    providers::SyncResult,
    providers::TestResult,
    activitywatch::ActivityWatchRule,
    activitywatch::BucketsReply,
    payroll::PayrollTemplate,
    payroll::PayrollSyncLog,
    payroll::PayrollPushResult,
);
