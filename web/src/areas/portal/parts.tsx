import { Link } from "react-router";
import { Badge, t, type Tone } from "../../kit";

export const portalApi = "/api/v1/client-portal";

const NAV: { to: string; label: string }[] = [
  { to: "/client-portal", label: "Dashboard" },
  { to: "/client-portal/projects", label: "Projects" },
  { to: "/client-portal/invoices", label: "Invoices" },
  { to: "/client-portal/time-entries", label: "Time Entries" },
  { to: "/client-portal/approvals", label: "Approvals" },
  { to: "/client-portal/issues", label: "Issues" },
  { to: "/client-portal/quotes", label: "Quotes" },
  { to: "/client-portal/documents", label: "Documents" },
  { to: "/client-portal/reports", label: "Reports" },
  { to: "/client-portal/activity", label: "Activity" },
  { to: "/client-portal/notifications", label: "Notifications" },
  { to: "/client-portal/messages", label: "Messages" },
];

/** The links of the old portal menu, on every portal page. */
export function PortalNav() {
  return (
    <nav aria-label={t("Client Portal")} className="row nav-links">
      {NAV.map((item) => (
        <Link key={item.to} to={item.to} className="btn small quiet">
          {t(item.label)}
        </Link>
      ))}
    </nav>
  );
}

export function invoiceTone(invoice: { payment_status: string; is_overdue: boolean }): Tone {
  if (invoice.payment_status === "fully_paid") return "good";
  if (invoice.is_overdue) return "bad";
  if (invoice.payment_status === "partially_paid") return "warn";
  return "neutral";
}

export function invoiceStatusLabel(invoice: { payment_status: string; is_overdue: boolean }): string {
  if (invoice.payment_status === "fully_paid") return t("Paid");
  if (invoice.is_overdue) return t("Overdue");
  if (invoice.payment_status === "partially_paid") return t("Partially paid");
  return t("Unpaid");
}

export function approvalTone(status: string): Tone {
  if (status === "approved") return "good";
  if (status === "rejected") return "bad";
  if (status === "pending") return "warn";
  return "neutral";
}

export function approvalLabel(status: string): string {
  if (status === "approved") return t("Approved");
  if (status === "rejected") return t("Rejected");
  if (status === "cancelled") return t("Cancelled");
  if (status === "pending") return t("Pending");
  return status;
}

export function issueStatusLabel(status: string): string {
  if (status === "open") return t("Open");
  if (status === "in_progress") return t("In progress");
  if (status === "resolved") return t("Resolved");
  if (status === "closed") return t("Closed");
  if (status === "cancelled") return t("Cancelled");
  return status;
}

export function issueStatusTone(status: string): Tone {
  if (status === "open") return "info";
  if (status === "in_progress") return "warn";
  if (status === "resolved") return "good";
  return "neutral";
}

export function priorityLabel(priority: string): string {
  if (priority === "low") return t("Low");
  if (priority === "high") return t("High");
  if (priority === "urgent") return t("Urgent");
  return t("Medium");
}

export function priorityTone(priority: string): Tone {
  if (priority === "urgent") return "bad";
  if (priority === "high") return "warn";
  if (priority === "medium") return "info";
  return "neutral";
}

export function NotificationTypeBadge({ kind }: { kind: string }) {
  const label = (() => {
    if (kind === "invoice_created") return t("New invoice");
    if (kind === "invoice_paid") return t("Payment received");
    if (kind === "invoice_overdue") return t("Overdue invoice");
    if (kind === "quote_available") return t("New quote");
    if (kind === "budget_alert") return t("Budget alert");
    if (kind === "time_entry_approval") return t("Time approval");
    if (kind === "project_milestone") return t("Milestone");
    if (kind === "project_status_change") return t("Project status");
    return t("Notice");
  })();
  return <Badge tone="info">{label}</Badge>;
}
