//! Kanban board columns, saved board templates and the board itself.
//! The old program: app/models/kanban_column.py, app/models/kanban_board_template.py,
//! app/routes/kanban.py and the kanban doors of app/routes/api_v1.py.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Permission, Setting};

fn manage() -> Need {
    Need::admin_or("manage_kanban")
}

pub fn area() -> Area {
    Area::new("kanban")
        .module("kanban")
        .permission(Permission {
            name: "manage_kanban",
            description: "Manage kanban board columns and templates",
            category: "tasks",
            roles: &[],
        })
        .routes(|r| {
            // The board of the new screen.
            r.get(
                "/api/v1/kanban/board",
                Need::signed_in().token("read:tasks"),
                api::board,
            )
            // The choices of the board and column screens.
            .get("/api/v1/kanban/options", Need::signed_in(), api::options)
            // The old session door of the kanban board.
            .get("/api/kanban/columns", Need::signed_in(), api::old_columns)
            // The old API v1 doors.
            .get(
                "/api/v1/kanban/columns",
                Need::signed_in().token("read:tasks"),
                api::list_columns,
            )
            .post(
                "/api/v1/kanban/columns",
                manage().token("write:tasks"),
                api::create_column,
            )
            .get(
                "/api/v1/kanban/columns/{id}",
                manage().token("read:tasks"),
                api::get_column,
            )
            .put(
                "/api/v1/kanban/columns/{id}",
                manage().token("write:tasks"),
                api::update_column,
            )
            .patch(
                "/api/v1/kanban/columns/{id}",
                manage().token("write:tasks"),
                api::update_column,
            )
            .delete(
                "/api/v1/kanban/columns/{id}",
                manage().token("write:tasks"),
                api::delete_column,
            )
            .post(
                "/api/v1/kanban/columns/{id}/toggle",
                manage().token("write:tasks"),
                api::toggle_column,
            )
            // Reorder: the old session path and the API v1 path.
            .post(
                "/api/kanban/columns/reorder",
                manage(),
                api::reorder_columns,
            )
            .post(
                "/api/v1/kanban/columns/reorder",
                manage().token("write:tasks"),
                api::reorder_columns,
            )
            // Saved board templates.
            .get(
                "/api/v1/kanban/templates",
                manage().token("read:tasks"),
                api::list_templates,
            )
            .post(
                "/api/v1/kanban/templates",
                manage().token("write:tasks"),
                api::save_template,
            )
            .post(
                "/api/v1/kanban/templates/{id}/apply",
                manage().token("write:tasks"),
                api::apply_template,
            )
            .delete(
                "/api/v1/kanban/templates/{id}",
                manage().token("write:tasks"),
                api::delete_template,
            )
        })
        .settings(&[Setting::bool(
            "ui_show_kanban_board",
            true,
            "Show Kanban Board in the menu",
        )
        .person()])
        .settings_page("kanban", &["ui_show_kanban_board"])
        .events(&["kanban_columns_updated"])
}

twb_core::export_types!(
    "kanban",
    store::Column,
    rules::ColumnSpec,
    store::Template,
    store::Board,
    store::BoardTask,
    store::BoardAssignee,
    store::ProjectOption,
    store::UserOption,
    store::Options,
    api::ColumnInput,
    api::ColumnChangeInput,
    api::ReorderInput,
    api::SaveTemplateInput,
    api::ApplyInput,
);
