import { lazy, useEffect, useMemo, useRef, type CSSProperties, type ComponentType, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "react-router";
import { api, ApiError, Badge, Button, EmptyState, ErrorBox, LinkButton, Loading, MeContext, t, type LiveEvent, type Me, type Tone } from "../../kit";
import { portalStyle, sanitizeHtml, scopeCss } from "./brand.ts";
import type { LoginInfo, PortalProfile } from "./types/index.ts";
import "./portal.css";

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
  if (invoice.payment_status === "fully_paid" || invoice.payment_status === "overpaid") return "good";
  if (invoice.is_overdue) return "bad";
  if (invoice.payment_status === "partially_paid") return "warn";
  return "neutral";
}

export function invoiceStatusLabel(invoice: { payment_status: string; is_overdue: boolean }): string {
  if (invoice.payment_status === "fully_paid" || invoice.payment_status === "overpaid") return t("Paid");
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


// ---------------------------------------------------------------------------
// The client portal layout: the office's own look, the client's settings and the live stream.
// ---------------------------------------------------------------------------

function usePortalCss(css: string | null | undefined) {
  useEffect(() => {
    const text = scopeCss(css);
    if (!text || typeof CSSStyleSheet === "undefined") return;
    const doc = document as Document & { adoptedStyleSheets?: CSSStyleSheet[] };
    if (!doc.adoptedStyleSheets) return;
    let sheet: CSSStyleSheet;
    try {
      sheet = new CSSStyleSheet();
      sheet.replaceSync(text);
    } catch {
      return;
    }
    doc.adoptedStyleSheets = [...doc.adoptedStyleSheets, sheet];
    return () => {
      doc.adoptedStyleSheets = (doc.adoptedStyleSheets ?? []).filter((s) => s !== sheet);
    };
  }, [css]);
}

/** The wrapper of every client page. `publicPage` is for sign-in, password and survey pages. */
export function PortalLayout({ children, publicPage = false }: { children?: ReactNode; publicPage?: boolean }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const profile = useQuery({
    queryKey: ["portal", "profile"],
    queryFn: () => api.get<PortalProfile>(`${portalApi}/profile`),
    enabled: !publicPage,
    retry: false,
  });
  const info = useQuery({
    queryKey: ["portal", "login-info"],
    queryFn: () => api.get<LoginInfo>(`${portalApi}/login-info`),
    enabled: publicPage,
    retry: false,
  });
  const look = publicPage ? info.data?.customization : profile.data?.customization;
  const style = portalStyle(publicPage ? info.data?.css_variables : profile.data?.css_variables, look);
  const headerHtml = useMemo(() => sanitizeHtml(look?.custom_header_html), [look?.custom_header_html]);
  const footerHtml = useMemo(() => sanitizeHtml(look?.custom_footer_html), [look?.custom_footer_html]);
  usePortalCss(look?.custom_css);
  const settings = profile.data?.settings;
  const me = useMemo<Me>(
    () => ({
      user: {
        id: 0,
        username: profile.data?.client.name ?? "",
        name: profile.data?.client.name ?? t("Client"),
        is_admin: false,
      },
      permissions: [],
      modules: ["client_portal"],
      settings: settings ? { ...settings } : {},
    }),
    [profile.data?.client.name, settings],
  );
  const signOut = async () => {
    try {
      await api.postOpen(`${portalApi}/logout`, {});
    } finally {
      client.clear();
      await navigate("/client-portal/login");
    }
  };
  // Someone of the office who follows a link here is signed in, but not as a client.
  if (!publicPage && profile.error instanceof ApiError && profile.error.status === 403)
    return (
      <EmptyState page title={t("These pages are for clients")} text={t("Sign in as a client to see them.")}>
        <LinkButton to="/client-portal/login" variant="primary">{t("Sign in as a client")}</LinkButton>
      </EmptyState>
    );
  if (!publicPage && profile.isError) return <ErrorBox error={profile.error} retry={() => void profile.refetch()} />;
  if (!publicPage && !profile.data) return <div className="portal-root"><Loading /></div>;
  return (
    <MeContext.Provider value={me}>
      <div className="portal-root" style={style as CSSProperties}>
        {!publicPage && (
          <header className="portal-bar">
            <span className="portal-bar-title">{look?.portal_title || profile.data?.client.name || t("Client Portal")}</span>
            <Button small onClick={() => void signOut()}>{t("Sign out")}</Button>
          </header>
        )}
        {headerHtml && <div className="portal-custom-header" dangerouslySetInnerHTML={{ __html: headerHtml }} />}
        {children}
        {footerHtml && <div className="portal-custom-footer" dangerouslySetInnerHTML={{ __html: footerHtml }} />}
      </div>
    </MeContext.Provider>
  );
}

/** A client page of the portal, inside the portal layout (signed in). */
export function withPortal(load: () => Promise<{ default: ComponentType }>): () => Promise<{ default: ComponentType }> {
  return async () => {
    const Screen = lazy(load);
    return {
      default: function PortalScreen() {
        return (
          <PortalLayout>
            <Screen />
          </PortalLayout>
        );
      },
    };
  };
}

/** A client page before sign-in (sign-in, password, survey). */
export function withPortalPublic(load: () => Promise<{ default: ComponentType }>): () => Promise<{ default: ComponentType }> {
  return async () => {
    const Screen = lazy(load);
    return {
      default: function PortalPublicScreen() {
        return (
          <PortalLayout publicPage>
            <Screen />
          </PortalLayout>
        );
      },
    };
  };
}

// The live updates of the client portal: only this client's events.
const portalListeners = new Set<(event: LiveEvent) => void>();
let portalSource: EventSource | null = null;

function openPortalLive() {
  if (portalSource || typeof EventSource === "undefined") return;
  portalSource = new EventSource(`${portalApi}/live`);
  portalSource.onmessage = (message) => {
    try {
      const event = JSON.parse(String(message.data)) as LiveEvent;
      portalListeners.forEach((listener) => listener(event));
    } catch {
      // Not JSON: a sign of life only.
    }
  };
}

export function usePortalLive(prefix: string, onEvent: (event: LiveEvent) => void) {
  const handler = useRef(onEvent);
  useEffect(() => {
    handler.current = onEvent;
  });
  useEffect(() => {
    const listener = (event: LiveEvent) => {
      if (event.event.startsWith(prefix)) handler.current(event);
    };
    portalListeners.add(listener);
    openPortalLive();
    return () => {
      portalListeners.delete(listener);
      if (!portalListeners.size) {
        portalSource?.close();
        portalSource = null;
      }
    };
  }, [prefix]);
}
