//! Repeating task templates: a schedule, a task to make each time, and the people it goes to.
//! The old program: app/models/recurring_task.py, app/routes/recurring_tasks.py,
//! app/routes/api_v1_recurring_tasks.py.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("repeattasks")
        .module("recurring_tasks")
        .routes(|r| {
            r.get(
                "/api/v1/recurring-tasks",
                Need::signed_in().token("read:tasks"),
                api::list,
            )
            .get(
                "/api/v1/recurring-tasks/options",
                Need::signed_in(),
                api::options,
            )
            .post(
                "/api/v1/recurring-tasks",
                Need::signed_in().token("write:tasks"),
                api::create,
            )
            .get(
                "/api/v1/recurring-tasks/{id}",
                Need::signed_in().token("read:tasks"),
                api::get,
            )
            .put(
                "/api/v1/recurring-tasks/{id}",
                Need::signed_in().token("write:tasks"),
                api::update,
            )
            .patch(
                "/api/v1/recurring-tasks/{id}",
                Need::signed_in().token("write:tasks"),
                api::update,
            )
            .delete(
                "/api/v1/recurring-tasks/{id}",
                Need::signed_in().token("write:tasks"),
                api::delete,
            )
            .post(
                "/api/v1/recurring-tasks/{id}/toggle",
                Need::signed_in().token("write:tasks"),
                api::toggle,
            )
            .post(
                "/api/v1/recurring-tasks/{id}/run-now",
                Need::signed_in().token("write:tasks"),
                api::run_now,
            )
        })
        .settings(&[Setting::bool(
            "ui_show_recurring_tasks",
            true,
            "Show Recurring Tasks in the menu",
        )
        .person()])
        .settings_page("repeattasks", &["ui_show_recurring_tasks"])
        .events(&[
            "recurring_task.created",
            "recurring_task.updated",
            "recurring_task.deleted",
        ])
}

twb_core::export_types!(
    "repeattasks",
    store::RecurringTask,
    store::Assignee,
    store::Options,
    store::ProjectOption,
    store::UserOption,
    api::RecurringTaskInput,
    api::RecurringTaskChange,
    api::RunNowReply,
    twb_core::Page<store::RecurringTask>,
    twb_core::ListQuery,
);
