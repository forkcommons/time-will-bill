//! Area `workflows`: automation rules, the template library, the run log and the workflow engine.
//!
//! Tables it writes: `workflow_rules`, `workflow_templates` and `workflow_executions`. An action
//! changes the rows of another area only through that area's public function, with the rights of
//! the owner of the rule.

pub mod api;
pub mod bridge;
pub mod engine;
pub mod listeners;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

/// Project keys that a workflow action may set, kept from a rule sent by a person who may not see
/// prices (an action for the project carries them in its `updates` object).
const ACTION_MONEY: &[&str] = &["hourly_rate", "budget_amount"];

pub fn area() -> Area {
    Area::new("workflows")
        .module("workflows")
        .settings(&[
            Setting::bool("ui_show_workflows", true, "Show Workflows in the menu").person(),
        ])
        .settings_page("workflows", &["ui_show_workflows"])
        .routes(|r| {
            // The old JSON API of the rules.
            r.get("/api/workflows", Need::signed_in(), api::api_list)
                .post(
                    "/api/workflows",
                    Need::signed_in().takes(ACTION_MONEY),
                    api::api_create,
                )
                .get(
                    "/api/workflows/{workflow_id}",
                    Need::signed_in(),
                    api::api_get,
                )
                .put(
                    "/api/workflows/{workflow_id}",
                    Need::signed_in().takes(ACTION_MONEY),
                    api::api_update,
                )
                .delete(
                    "/api/workflows/{workflow_id}",
                    Need::signed_in(),
                    api::api_delete,
                )
                .post(
                    "/api/workflows/{workflow_id}/test",
                    Need::signed_in(),
                    api::api_test,
                )
                // The old /api/v1 API for templates and run history.
                .get(
                    "/api/v1/workflows/templates",
                    Need::signed_in().token("read:projects"),
                    api::list_templates,
                )
                .get(
                    "/api/v1/workflows/templates/{template_id}",
                    Need::signed_in().token("read:projects"),
                    api::get_template,
                )
                .get(
                    "/api/v1/workflows/executions",
                    Need::signed_in().token("read:projects"),
                    api::list_executions,
                )
                // Doors of the screens.
                .post("/api/v1/workflows/try", Need::signed_in(), api::try_rule)
                .post(
                    "/api/v1/workflows/{workflow_id}/toggle",
                    Need::signed_in(),
                    api::toggle,
                )
                .post(
                    "/api/v1/workflows/{workflow_id}/builder",
                    Need::signed_in().takes(ACTION_MONEY),
                    api::builder_save,
                )
                .post(
                    "/api/v1/workflows/templates",
                    Need::admin(),
                    api::create_template,
                )
                .put(
                    "/api/v1/workflows/templates/{template_id}",
                    Need::admin(),
                    api::edit_template,
                )
                .delete(
                    "/api/v1/workflows/templates/{template_id}",
                    Need::admin(),
                    api::delete_template,
                )
                .post(
                    "/api/v1/workflows/templates/{template_id}/use",
                    Need::signed_in(),
                    api::use_template,
                )
        })
        // Domain events of the other areas. The events of workflow actions have no actor, so the
        // listeners of task and time entries skip them: a rule never starts itself.
        .listen("task.created", listeners::on_task_created)
        .listen("task.status_changed", listeners::on_task_status_changed)
        .listen("time_entry.created", listeners::on_time_entry_created)
        .listen("time_entry.stopped", listeners::on_time_entry_stopped)
        .listen(
            "time_entry.idle_prompt_resolved",
            listeners::on_time_entry_idle_resolved,
        )
        .listen("invoice.created", listeners::on_invoice_created)
        .listen("invoice.paid", listeners::on_invoice_paid)
        .listen("budget_alert.created", listeners::on_budget_alert)
        .listen(
            "task.deadline_approaching",
            listeners::on_deadline_approaching,
        )
}

twb_core::export_types!(
    "workflows",
    store::Rule,
    store::Template,
    store::Execution,
    api::TryAction,
    api::TryReply,
);
