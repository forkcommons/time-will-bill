import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";
import { withPortal, withPortalPublic } from "./parts.tsx";

const module = "client_portal";

export const routes: Area["routes"] = [
  { path: "/clients/:id/portal-customization", module, permission: "admin", sample: "/clients/1/portal-customization", load: () => import("./Customization.tsx") },
  { path: "/admin/client-surveys", permission: "admin", load: () => import("./Surveys.tsx") },
];

// Client pages live outside the office frame: a client session has no office doors.
export const publicRoutes: Area["publicRoutes"] = [
  { path: "/client-portal", module, load: withPortal(() => import("./Dashboard.tsx")) },
  { path: "/client-portal/error", module, load: withPortal(() => import("./ErrorPage.tsx")) },
  { path: "/client-portal/projects", module, load: withPortal(() => import("./Projects.tsx")) },
  { path: "/client-portal/projects/:id/comments", module, sample: "/client-portal/projects/1/comments", load: withPortal(() => import("./ProjectComments.tsx")) },
  { path: "/client-portal/invoices", module, load: withPortal(() => import("./Invoices.tsx")) },
  { path: "/client-portal/invoices/:id", module, sample: "/client-portal/invoices/1", load: withPortal(() => import("./InvoiceDetail.tsx")) },
  { path: "/client-portal/payment/success", module, load: withPortal(() => import("./PaymentSuccess.tsx")) },
  { path: "/client-portal/time-entries", module, load: withPortal(() => import("./TimeEntries.tsx")) },
  { path: "/client-portal/approvals", module, load: withPortal(() => import("./Approvals.tsx")) },
  { path: "/client-portal/approvals/:id", module, sample: "/client-portal/approvals/1", load: withPortal(() => import("./ApprovalDetail.tsx")) },
  { path: "/client-portal/issues", module, load: withPortal(() => import("./Issues.tsx")) },
  { path: "/client-portal/issues/new", module, load: withPortal(() => import("./NewIssue.tsx")) },
  { path: "/client-portal/issues/:id", module, sample: "/client-portal/issues/1", load: withPortal(() => import("./IssueDetail.tsx")) },
  { path: "/client-portal/notifications", module, load: withPortal(() => import("./Notifications.tsx")) },
  { path: "/client-portal/messages", module, load: withPortal(() => import("./Messages.tsx")) },
  { path: "/client-portal/documents", module, load: withPortal(() => import("./Documents.tsx")) },
  { path: "/client-portal/activity", module, load: withPortal(() => import("./Activity.tsx")) },
  { path: "/client-portal/reports", module, load: withPortal(() => import("./Reports.tsx")) },
  { path: "/client-portal/login", module, load: withPortalPublic(() => import("./PortalLogin.tsx")) },
  { path: "/client-portal/set-password", module, load: withPortalPublic(() => import("./SetPassword.tsx")) },
  { path: "/client-portal/survey/:token", module, sample: "/client-portal/survey/demo-token", load: withPortalPublic(() => import("./Survey.tsx")) },
];

export const menu: Area["menu"] = [
  { id: "client_portal", group: "team", label: msg("Client Portal"), to: "/client-portal", module },
  { id: "client_surveys", group: "office", label: msg("Client feedback"), to: "/admin/client-surveys", permission: "admin" },
];

export const commands: Area["commands"] = [
  { id: "goto-client-portal", label: msg("Go to Client Portal"), keys: "g o", to: "/client-portal", module },
];
