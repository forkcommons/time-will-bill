import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "client_portal";

export const routes: Area["routes"] = [
  { path: "/client-portal", module, load: () => import("./Dashboard.tsx") },
  { path: "/client-portal/error", module, load: () => import("./ErrorPage.tsx") },
  { path: "/client-portal/projects", module, load: () => import("./Projects.tsx") },
  { path: "/client-portal/projects/:id/comments", module, sample: "/client-portal/projects/1/comments", load: () => import("./ProjectComments.tsx") },
  { path: "/client-portal/invoices", module, load: () => import("./Invoices.tsx") },
  { path: "/client-portal/invoices/:id", module, sample: "/client-portal/invoices/1", load: () => import("./InvoiceDetail.tsx") },
  { path: "/client-portal/payment/success", module, load: () => import("./PaymentSuccess.tsx") },
  { path: "/client-portal/time-entries", module, load: () => import("./TimeEntries.tsx") },
  { path: "/client-portal/approvals", module, load: () => import("./Approvals.tsx") },
  { path: "/client-portal/approvals/:id", module, sample: "/client-portal/approvals/1", load: () => import("./ApprovalDetail.tsx") },
  { path: "/client-portal/issues", module, load: () => import("./Issues.tsx") },
  { path: "/client-portal/issues/new", module, load: () => import("./NewIssue.tsx") },
  { path: "/client-portal/issues/:id", module, sample: "/client-portal/issues/1", load: () => import("./IssueDetail.tsx") },
  { path: "/client-portal/notifications", module, load: () => import("./Notifications.tsx") },
  { path: "/client-portal/messages", module, load: () => import("./Messages.tsx") },
  { path: "/client-portal/documents", module, load: () => import("./Documents.tsx") },
  { path: "/client-portal/activity", module, load: () => import("./Activity.tsx") },
  { path: "/client-portal/reports", module, load: () => import("./Reports.tsx") },
  { path: "/clients/:id/portal-customization", module, permission: "admin", sample: "/clients/1/portal-customization", load: () => import("./Customization.tsx") },
  { path: "/admin/client-surveys", permission: "admin", load: () => import("./Surveys.tsx") },
];

export const publicRoutes: Area["publicRoutes"] = [
  { path: "/client-portal/login", module, load: () => import("./PortalLogin.tsx") },
  { path: "/client-portal/set-password", module, load: () => import("./SetPassword.tsx") },
  { path: "/client-portal/survey/:token", module, sample: "/client-portal/survey/demo-token", load: () => import("./Survey.tsx") },
];

export const menu: Area["menu"] = [
  { id: "client_portal", group: "team", label: msg("Client Portal"), to: "/client-portal", module },
  { id: "client_surveys", group: "office", label: msg("Client feedback"), to: "/admin/client-surveys", permission: "admin" },
];

export const commands: Area["commands"] = [
  { id: "goto-client-portal", label: msg("Go to Client Portal"), keys: "g o", to: "/client-portal", module },
];
