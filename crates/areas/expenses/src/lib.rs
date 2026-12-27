//! Area `expenses`: expenses, their approval and reimbursement, receipts, the category directory
//! with budgets, and the expense side of bills and the Harvest move.

pub mod api;
pub mod categories;
pub mod harvest;
pub mod invoice;
pub mod ocr;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Permission, Setting};

const APPROVER: Need = Need::any(&["view_all_time_entries", "approve_expenses"]);
/// The money keys of an expense that stay visible on doors that give the person's own rows or the
/// rows they may approve.
const OWN_MONEY: &[&str] = &["amount", "tax_amount", "total_amount", "unit_price"];
/// The money keys that an expense form takes from a person who may not see prices.
const TYPED: &[&str] = &["amount", "tax_amount"];
/// The budget keys that an expense category form takes from a person who may not see prices.
const CATEGORY_MONEY: &[&str] = &["monthly_budget", "quarterly_budget", "yearly_budget"];

pub fn area() -> Area {
    Area::new("expenses")
        .module("expenses")
        .permission(Permission {
            name: "expense_categories.view",
            description: "View expense categories and their budgets",
            category: "expenses",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "expense_categories.create",
            description: "Create expense categories",
            category: "expenses",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "expense_categories.update",
            description: "Edit expense categories",
            category: "expenses",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "expense_categories.delete",
            description: "Deactivate expense categories",
            category: "expenses",
            roles: &["admin"],
        })
        .permission(Permission {
            name: "approve_expenses",
            description: "Approve and reject expenses",
            category: "expenses",
            roles: &["admin"],
        })
        .routes(|r| {
            // Expense categories.
            r.get(
                "/api/v1/expense-categories",
                Need::signed_in()
                    .shows(&["unit_price"])
                    .token("read:expenses"),
                api::category_list,
            )
            .post(
                "/api/v1/expense-categories",
                Need::perm("expense_categories.create")
                    .token("write:expenses")
                    .takes(CATEGORY_MONEY),
                api::category_create,
            )
            .get(
                "/api/v1/expense-categories/budget-alerts",
                Need::perm("expense_categories.view").token("read:expenses"),
                api::budget_alerts,
            )
            .get(
                "/api/v1/expense-categories/{id}",
                Need::signed_in()
                    .shows(&["unit_price"])
                    .token("read:expenses"),
                api::category_get,
            )
            .put(
                "/api/v1/expense-categories/{id}",
                Need::perm("expense_categories.update")
                    .token("write:expenses")
                    .takes(CATEGORY_MONEY),
                api::category_update,
            )
            .patch(
                "/api/v1/expense-categories/{id}",
                Need::perm("expense_categories.update")
                    .token("write:expenses")
                    .takes(CATEGORY_MONEY),
                api::category_update,
            )
            .post(
                "/api/v1/expense-categories/{id}/delete",
                Need::perm("expense_categories.delete").token("write:expenses"),
                api::category_deactivate,
            )
            // Expenses.
            .get(
                "/api/v1/expenses",
                Need::signed_in().shows(OWN_MONEY).token("read:expenses"),
                api::list,
            )
            .post(
                "/api/v1/expenses",
                Need::signed_in()
                    .shows(OWN_MONEY)
                    .takes(TYPED)
                    .token("write:expenses"),
                api::create,
            )
            .get(
                "/api/v1/expenses/choices",
                Need::signed_in().token("read:expenses"),
                api::choices,
            )
            .get(
                "/api/v1/expenses/approvals",
                APPROVER.shows(OWN_MONEY).token("read:expenses"),
                api::approvals,
            )
            .get(
                "/api/v1/expenses/pending-count",
                Need::signed_in(),
                api::pending_count,
            )
            .get(
                "/api/v1/expenses/dashboard",
                Need::signed_in().shows(OWN_MONEY).token("read:expenses"),
                api::dashboard,
            )
            .get(
                "/api/v1/expenses/export",
                Need::signed_in().shows(OWN_MONEY).token("read:expenses"),
                api::export,
            )
            .get(
                "/api/v1/expenses/ocr-status",
                Need::signed_in(),
                api::ocr_status,
            )
            .post(
                "/api/v1/expenses/scan-receipt",
                Need::signed_in(),
                api::scan_receipt,
            )
            .post(
                "/api/v1/expenses/bulk-approve",
                APPROVER.token("write:expenses"),
                api::bulk_approve,
            )
            .post(
                "/api/v1/expenses/bulk-delete",
                Need::signed_in().token("write:expenses"),
                api::bulk_delete,
            )
            .post(
                "/api/v1/expenses/bulk-status",
                Need::signed_in().token("write:expenses"),
                api::bulk_status,
            )
            .get(
                "/api/v1/expenses/{id}",
                Need::signed_in().shows(OWN_MONEY).token("read:expenses"),
                api::get,
            )
            .get(
                "/api/v1/expenses/{id}/receipt",
                Need::signed_in().token("read:expenses"),
                api::receipt,
            )
            .put(
                "/api/v1/expenses/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY)
                    .takes(TYPED)
                    .token("write:expenses"),
                api::update,
            )
            .patch(
                "/api/v1/expenses/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY)
                    .takes(TYPED)
                    .token("write:expenses"),
                api::update,
            )
            .delete(
                "/api/v1/expenses/{id}",
                Need::signed_in().token("write:expenses"),
                api::soft_delete,
            )
            .post(
                "/api/v1/expenses/{id}/delete",
                Need::signed_in().token("write:expenses"),
                api::hard_delete,
            )
            .post(
                "/api/v1/expenses/{id}/approve",
                APPROVER.shows(OWN_MONEY).token("write:expenses"),
                api::approve,
            )
            .post(
                "/api/v1/expenses/{id}/reject",
                APPROVER.shows(OWN_MONEY).token("write:expenses"),
                api::reject,
            )
            .post(
                "/api/v1/expenses/{id}/reimburse",
                Need::admin().shows(OWN_MONEY).token("write:expenses"),
                api::reimburse,
            )
            // The expense report.
            .get(
                "/api/v1/reports/expenses",
                Need::admin().token("read:reports"),
                api::report,
            )
        })
        .settings(&[Setting::bool("ui_show_expenses", true, "Show Expenses in the menu").person()])
        .settings_page("expenses", &["ui_show_expenses"])
        .price_keys(&[
            "amount",
            "tax_amount",
            "total_amount",
            "monthly_budget",
            "quarterly_budget",
            "yearly_budget",
            "spent",
            "budget_amount",
            "remaining_amount",
            "utilization_percent",
        ])
        .events(&[
            "expense.created",
            "expense.updated",
            "expense.deleted",
            "expense.approved",
            "expense.rejected",
            "expense.reimbursed",
            "expense_category.created",
            "expense_category.updated",
        ])
}

twb_core::export_types!(
    "expenses",
    store::Expense,
    rules::Status,
    categories::ExpenseCategory,
    rules::Utilization,
    store::Dashboard,
    store::CategoryStat,
    store::Choices,
    store::NamedChoice,
    store::ProjectChoice,
    store::UserChoice,
    store::StatusChoice,
    store::ExpenseReport,
    store::ReportFilters,
    store::ProjectTotal,
    store::UserTotal,
    store::CategoryTotal,
    ocr::ReceiptData,
    ocr::Suggestions,
    ocr::ItemAmount,
    ocr::EnhancedReceipt,
    api::BulkApproveReply,
    api::BulkReply,
    api::BulkStatusReply,
    twb_core::Page<store::Expense>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "expenses");
    }
}
