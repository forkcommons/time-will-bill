//! Tasks: tasks, assignees, checklists, dependencies and project milestones.
//! The old program: app/routes/tasks.py, app/routes/api_v1_tasks.py, app/routes/milestones.py.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

pub use store::save_task;

pub fn area() -> Area {
    Area::new("tasks")
        .module("tasks")
        .routes(|r| {
            r.get(
                "/api/v1/tasks",
                Need::signed_in().token("read:tasks"),
                api::list,
            )
            .post(
                "/api/v1/tasks",
                Need::signed_in().token("write:tasks"),
                api::create,
            )
            .get("/api/v1/tasks/options", Need::signed_in(), api::options)
            .get("/api/v1/tasks/export", Need::signed_in(), api::export)
            .get(
                "/api/v1/tasks/deadlines",
                Need::signed_in().token("read:tasks"),
                api::deadlines,
            )
            .post(
                "/api/v1/tasks/bulk-delete",
                Need::signed_in().token("write:tasks"),
                api::bulk_delete,
            )
            .post(
                "/api/v1/tasks/bulk-status",
                Need::signed_in().token("write:tasks"),
                api::bulk_status,
            )
            .post(
                "/api/v1/tasks/bulk-priority",
                Need::signed_in().token("write:tasks"),
                api::bulk_priority,
            )
            .post(
                "/api/v1/tasks/bulk-due-date",
                Need::signed_in().token("write:tasks"),
                api::bulk_due_date,
            )
            .post(
                "/api/v1/tasks/bulk-assign",
                Need::signed_in().token("write:tasks"),
                api::bulk_assign,
            )
            .post(
                "/api/v1/tasks/bulk-move-project",
                Need::signed_in().token("write:tasks"),
                api::bulk_move_project,
            )
            .get(
                "/api/v1/tasks/{id}",
                Need::signed_in().token("read:tasks"),
                api::detail,
            )
            .put(
                "/api/v1/tasks/{id}",
                Need::signed_in().token("write:tasks"),
                api::update,
            )
            .patch(
                "/api/v1/tasks/{id}",
                Need::signed_in().token("write:tasks"),
                api::update,
            )
            .delete(
                "/api/v1/tasks/{id}",
                Need::signed_in().token("write:tasks"),
                api::delete,
            )
            .post(
                "/api/v1/tasks/{id}/status",
                Need::signed_in().token("write:tasks"),
                api::change_status,
            )
            .post(
                "/api/v1/tasks/{id}/priority",
                Need::signed_in().token("write:tasks"),
                api::change_priority,
            )
            .post(
                "/api/v1/tasks/{id}/assign",
                Need::signed_in().token("write:tasks"),
                api::assign,
            )
            .post(
                "/api/v1/tasks/{id}/checklist",
                Need::signed_in(),
                api::checklist_add,
            )
            .post(
                "/api/v1/tasks/{id}/checklist/reorder",
                Need::signed_in(),
                api::checklist_reorder,
            )
            .post(
                "/api/v1/tasks/checklist/{item_id}/toggle",
                Need::signed_in(),
                api::checklist_toggle,
            )
            .post(
                "/api/v1/tasks/checklist/{item_id}/edit",
                Need::signed_in(),
                api::checklist_edit,
            )
            .post(
                "/api/v1/tasks/checklist/{item_id}/delete",
                Need::signed_in(),
                api::checklist_delete,
            )
            .post(
                "/api/v1/tasks/{id}/dependencies",
                Need::signed_in(),
                api::dependency_add,
            )
            .delete(
                "/api/v1/tasks/{id}/dependencies/{dep_id}",
                Need::signed_in(),
                api::dependency_delete,
            )
            // The old doors of the old screens: same path, fields and status codes.
            .get("/api/tasks", Need::signed_in(), api::old_tasks)
            .post("/api/tasks/create", Need::signed_in(), api::old_create)
            .get("/api/tasks/{id}", Need::signed_in(), api::old_task)
            .put("/api/tasks/{id}/status", Need::signed_in(), api::old_status)
            .get(
                "/api/projects/{project_id}/tasks",
                Need::signed_in(),
                api::old_project_tasks,
            )
            .get(
                "/api/deadlines/upcoming",
                Need::signed_in(),
                api::old_deadlines,
            )
            // Milestones.
            .get(
                "/api/v1/projects/{id}/milestones",
                Need::signed_in(),
                api::milestones,
            )
            .post(
                "/api/v1/projects/{id}/milestones",
                Need::signed_in(),
                api::milestone_create,
            )
            .get("/api/v1/milestones/{id}", Need::signed_in(), api::milestone)
            .put(
                "/api/v1/milestones/{id}",
                Need::signed_in(),
                api::milestone_update,
            )
            .delete(
                "/api/v1/milestones/{id}",
                Need::signed_in(),
                api::milestone_delete,
            )
        })
        .settings(&[
            Setting::bool(
                "notification_task_assigned",
                true,
                "Email me when I am assigned to a task",
            )
            .person(),
            Setting::bool(
                "notification_task_comments",
                true,
                "Email me about comments on my tasks",
            )
            .person(),
        ])
        .settings_page(
            "tasks",
            &["notification_task_assigned", "notification_task_comments"],
        )
        .events(&[
            "task.created",
            "task.updated",
            "task.deleted",
            "task.completed",
            "task.assigned",
            "task.status_changed",
            "task.deadline_approaching",
        ])
        .price_keys(&["hourly_rate"])
        .job(Job::daily(
            "check_task_deadlines",
            8,
            30,
            store::deadline_check,
        ))
        // Inside the project delete and copy transactions of the projects area.
        .project_delete("project.delete.tasks", store::delete_for_project)
        .project_copy(store::copy_for_project)
}

twb_core::export_types!(
    "tasks",
    store::Task,
    store::Assignee,
    store::ChecklistItem,
    store::ChecklistState,
    store::Dependency,
    store::DependentTask,
    store::SiblingTask,
    store::TaskTimeEntry,
    store::TaskHistory,
    store::TaskPermissions,
    store::TaskDetail,
    store::Milestone,
    store::MilestoneList,
    store::MilestoneDetail,
    store::ProjectBrief,
    store::UpcomingDeadline,
    store::TaskOptions,
    store::ProjectOption,
    store::UserOption,
    store::KanbanColumnOption,
    store::MilestoneOption,
    store::CustomFieldOption,
    store::BulkResult,
    store::SimpleTask,
    api::TaskInput,
    api::TaskChange,
    api::StatusInput,
    api::PriorityInput,
    api::AssignInput,
    api::TextInput,
    api::ReorderInput,
    api::DependencyInput,
    api::MilestoneInput,
    api::MilestoneChange,
    api::InlineTaskInput,
    api::BulkIds,
    api::BulkStatusInput,
    api::BulkPriorityInput,
    api::BulkDueDateInput,
    api::BulkAssignInput,
    api::BulkMoveInput,
    api::Pagination,
    api::TaskListReply,
    twb_core::ListQuery,
);
