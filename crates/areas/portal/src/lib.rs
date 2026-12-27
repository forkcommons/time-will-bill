//! Area `portal`: the client portal. Clients sign in to see bills, quotes, hours to approve,
//! projects, files, issues, messages, reports and their activity. The old program:
//! app/routes/client_portal.py, app/routes/api_v1_client_portal.py,
//! app/routes/client_portal_customization.py, app/services/client_*.py and the client portal
//! models. Quote pages live in the `quotes` area under `/api/v1/client-portal/quotes`.

pub mod api;
pub mod listeners;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

fn portal_page() -> Need {
    Need::client().shows(api::PORTAL_MONEY)
}

pub fn area() -> Area {
    Area::new("portal")
        .module("client_portal")
        // Names that the portal replies show and that are also price keys of other areas.
        .price_keys(&["taxable", "overpaid_invoice_amount"])
        .settings(&[Setting::bool(
            "ui_show_client_portal",
            true,
            "Show Client Portal in the menu",
        )
        .person()])
        .settings_page("portal", &["ui_show_client_portal"])
        .routes(|r| {
            // Sign-in and the public pages by token.
            r.post(
                "/api/v1/client-portal/login",
                Need::public("client portal sign-in").allows_client(),
                api::login,
            )
            .post(
                "/api/v1/client-portal/logout",
                Need::public("client portal sign-out").allows_client(),
                api::logout,
            )
            .get(
                "/api/v1/client-portal/login-info",
                Need::public("the sign-in page reads the branding of a custom domain")
                    .allows_client(),
                api::login_info,
            )
            .get(
                "/api/v1/client-portal/set-password/{token}",
                Need::public("a password setup link opens this").allows_client(),
                api::set_password_info,
            )
            .post(
                "/api/v1/client-portal/set-password",
                Need::public("a password setup link sets the password").allows_client(),
                api::set_password,
            )
            .get(
                "/api/v1/client-portal/survey/{token}",
                Need::public("a client opens the feedback survey by its token").allows_client(),
                api::survey_get,
            )
            .post(
                "/api/v1/client-portal/survey/{token}",
                Need::public("a client sends the feedback survey by its token").allows_client(),
                api::survey_submit,
            )
            .get(
                "/uploads/portal_customization/{filename}",
                Need::public("a logo uploaded by the admin customization page").allows_client(),
                api::serve_portal_upload,
            )
            // Portal screens.
            .get("/api/v1/client-portal/profile", portal_page(), api::profile)
            .get(
                "/api/v1/client-portal/dashboard",
                portal_page(),
                api::dashboard,
            )
            .get(
                "/api/v1/client-portal/dashboard/preferences",
                portal_page(),
                api::dashboard_prefs,
            )
            .post(
                "/api/v1/client-portal/dashboard/preferences",
                portal_page(),
                api::dashboard_prefs_save,
            )
            .get(
                "/api/v1/client-portal/projects",
                portal_page(),
                api::projects,
            )
            .get(
                "/api/v1/client-portal/projects/{id}/comments",
                portal_page(),
                api::project_comments_get,
            )
            .post(
                "/api/v1/client-portal/projects/{id}/comments",
                portal_page(),
                api::project_comments_post,
            )
            .get(
                "/api/v1/client-portal/invoices",
                portal_page(),
                api::invoices,
            )
            .get(
                "/api/v1/client-portal/invoices/{id}",
                portal_page(),
                api::invoice_get,
            )
            .get(
                "/api/v1/client-portal/invoices/{id}/pdf",
                portal_page(),
                api::invoice_pdf,
            )
            .get(
                "/api/v1/client-portal/invoices/{id}/pay",
                portal_page(),
                api::invoice_pay,
            )
            .post(
                "/api/v1/client-portal/invoices/{id}/checkout",
                portal_page(),
                api::invoice_checkout,
            )
            .get(
                "/api/v1/client-portal/payment/success",
                portal_page(),
                api::payment_success,
            )
            .get(
                "/api/v1/client-portal/time-entries",
                portal_page(),
                api::time_entries,
            )
            .get(
                "/api/v1/client-portal/approvals",
                portal_page(),
                api::approvals,
            )
            .get(
                "/api/v1/client-portal/approvals/{id}",
                portal_page(),
                api::approval_get,
            )
            .post(
                "/api/v1/client-portal/approvals/{id}/approve",
                portal_page(),
                api::approval_approve,
            )
            .post(
                "/api/v1/client-portal/approvals/{id}/reject",
                portal_page(),
                api::approval_reject,
            )
            .get(
                "/api/v1/client-portal/notifications",
                portal_page(),
                api::notifications,
            )
            .post(
                "/api/v1/client-portal/notifications/mark-all-read",
                portal_page(),
                api::notifications_mark_all_read,
            )
            .post(
                "/api/v1/client-portal/notifications/{id}/read",
                portal_page(),
                api::notification_read,
            )
            .get(
                "/api/v1/client-portal/messages",
                portal_page(),
                api::messages,
            )
            .post(
                "/api/v1/client-portal/messages",
                portal_page(),
                api::message_send,
            )
            .get(
                "/api/v1/client-portal/messages/poll",
                portal_page(),
                api::messages_poll,
            )
            .get(
                "/api/v1/client-portal/messages/stream",
                portal_page(),
                api::messages_stream,
            )
            .get(
                "/api/v1/client-portal/live",
                Need::client(),
                api::client_live,
            )
            .get(
                "/api/v1/client-portal/documents",
                portal_page(),
                api::documents,
            )
            .get(
                "/api/v1/client-portal/documents/{id}/download",
                portal_page(),
                api::document_download,
            )
            .get("/api/v1/client-portal/issues", portal_page(), api::issues)
            .post(
                "/api/v1/client-portal/issues",
                portal_page(),
                api::issue_create,
            )
            .get(
                "/api/v1/client-portal/issues/{id}",
                portal_page(),
                api::issue_get,
            )
            .get(
                "/api/v1/client-portal/activity",
                portal_page(),
                api::activity,
            )
            .get("/api/v1/client-portal/reports", portal_page(), api::reports)
            // Admin pages.
            .get(
                "/api/v1/clients/{id}/portal-customization",
                Need::admin(),
                api::customization_get,
            )
            .put(
                "/api/v1/clients/{id}/portal-customization",
                Need::admin(),
                api::customization_save,
            )
            .post(
                "/api/v1/clients/{id}/portal-customization/logo",
                Need::admin(),
                api::customization_logo,
            )
            .get(
                "/api/v1/admin/client-surveys",
                Need::admin(),
                api::admin_surveys,
            )
            // Old REST API for client portal tokens.
            .get(
                "/api/v1/portal/projects",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_projects,
            )
            .get(
                "/api/v1/portal/invoices",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_invoices,
            )
            .get(
                "/api/v1/portal/invoices/{id}",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_invoice_get,
            )
            .get(
                "/api/v1/portal/time-entries",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_time_entries,
            )
            .get(
                "/api/v1/portal/messages",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_messages,
            )
            .post(
                "/api/v1/portal/messages",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_message_send,
            )
            .post(
                "/api/v1/portal/approvals/{id}/approve",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_approve,
            )
            .post(
                "/api/v1/portal/approvals/{id}/reject",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_reject,
            )
            .get(
                "/api/v1/portal/documents",
                Need::public("a portal API token (checked by the handler)").allows_client(),
                api::token_documents,
            )
        })
        .events(&[
            "client_notification.created",
            "portal.refresh",
            "client_approval.updated",
        ])
        .listen("quote.available", listeners::quote_available)
        .listen("invoice.created", listeners::invoice_created)
        .listen("invoice.updated", listeners::invoice_created)
        .listen("invoice.sent", listeners::invoice_created)
        .listen("invoice.overdue", listeners::invoice_overdue)
        .listen("invoice.paid", listeners::invoice_paid)
        .listen("payment.created", listeners::payment_created)
        .listen("budget_alert.created", listeners::budget_alert_created)
        .listen("project.archived", listeners::project_closed)
        .listen("project.updated", listeners::project_closed)
}

twb_core::export_types!(
    "portal",
    store::ClientInfo,
    store::PortalLink,
    store::Customization,
    store::DashboardPrefs,
    store::PortalProject,
    store::PortalTimeEntry,
    store::PortalInvoice,
    store::InvoiceItemView,
    store::TaxLineView,
    store::PortalInvoiceDetail,
    store::ApprovalEntry,
    store::ApprovalView,
    store::PortalNotification,
    store::MessageView,
    store::DocumentView,
    store::PortalIssue,
    store::CommentView,
    store::FeedItem,
    store::ReportProject,
    store::ReportProjectHours,
    store::InvoiceSummary,
    store::TaskProjectSummary,
    store::TaskSummary,
    store::TimeByDate,
    store::ReportEntry,
    store::ReportData,
    store::SurveyView,
    store::SurveyAdminRow,
    store::SurveyAdminStats,
    store::SurveyAdminReply,
    store::PortalProfile,
    store::ProjectHours,
    store::Dashboard,
    api::LoginClient,
    api::LoginInfo,
    api::SetPasswordInfo,
    api::SurveyReply,
    api::ProjectsReply,
    api::ProjectRef,
    api::ProjectCommentsReply,
    api::InvoicesReply,
    api::InvoiceReply,
    api::PayInfo,
    api::CheckoutReply,
    api::PaymentSuccess,
    api::TimeEntriesReply,
    api::ApprovalsReply,
    api::ApprovalReply,
    api::NotificationsReply,
    api::MessagesReply,
    api::DocumentsReply,
    api::IssuesReply,
    api::IssueReply,
    api::ActivityReply,
    api::CustomizationAdmin,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "portal");
    }
}
