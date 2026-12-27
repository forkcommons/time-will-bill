import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Badge, Button, Card, Data, DateText, Dialog, ErrorBox, Facts, Grid, Hours, LinkButton, Loading, Money, Num, PageHead, Row, Stack, StatTile, formatMoney, t, useToast } from "../../kit";
import { PortalNav, invoiceStatusLabel, invoiceTone, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { Dashboard as DashboardData, PortalProfile } from "./types/index.ts";

const WIDGETS: { id: string; label: string }[] = [
  { id: "stats", label: "Statistics cards" },
  { id: "pending_actions", label: "Pending actions" },
  { id: "projects", label: "Projects" },
  { id: "invoices", label: "Recent invoices" },
  { id: "time_entries", label: "Recent time entries" },
];

export default function PortalDashboard() {
  const toast = useToast();
  const profile = useQuery({ queryKey: ["portal", "profile"], queryFn: () => api.get<PortalProfile>(`${portalApi}/profile`) });
  const dash = useQuery({ queryKey: ["portal", "dashboard"], queryFn: () => api.get<DashboardData>(`${portalApi}/dashboard`) });
  const [open, setOpen] = useState(false);
  const [chosen, setChosen] = useState<string[]>([]);
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useLive("client_notification.", () => {
    void dash.refetch();
    void profile.refetch();
  });
  useLive("client_approval.", () => void dash.refetch());
  useLive("client_message.", () => void dash.refetch());

  if (dash.isError) return <ErrorBox error={dash.error} retry={() => void dash.refetch()} />;
  if (!dash.data || !profile.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("Client Portal")} />
        <Loading />
      </Stack>
    );
  }
  const data = dash.data;
  const custom = data.customization;
  const order = data.widgets.widget_order.filter((id) => data.widgets.widget_ids.includes(id));
  const shown = (id: string) => order.includes(id);
  const empty = data.total_projects === 0 && data.total_invoices === 0 && data.total_time_entries === 0;

  const startCustomize = () => {
    setChosen([...data.widgets.widget_ids]);
    setProblem(null);
    setOpen(true);
  };
  const save = async () => {
    if (!chosen.length) {
      setProblem(t("Select at least one widget."));
      return;
    }
    setSaving(true);
    try {
      await api.post(`${portalApi}/dashboard/preferences`, { widget_ids: chosen, widget_order: chosen });
      await dash.refetch();
      await profile.refetch();
      setOpen(false);
      toast(t("Dashboard layout saved."));
    } catch (e) {
      setProblem((e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={custom.portal_title || t("Client Portal")}
        raw={Boolean(custom.portal_title)}
        sub={t("Welcome, {name}", { name: data.client.name })}
        actions={<Button onClick={startCustomize}>{t("Customize dashboard")}</Button>}
      />
      {empty && (
        <Card title={t("Welcome to your client portal")}>
          <p>{t("You are signed in as {name}. Projects, invoices, and time entries will appear here once your team shares them with you.", { name: data.client.name })}</p>
        </Card>
      )}
      {custom.welcome_message && <Card><p data-raw="">{custom.welcome_message}</p></Card>}
      {profile.data.links.length > 0 && (
        <Card title={t("Links")}>
          <Row>
            {profile.data.links.map((link) => (
              <a key={link.id} className="btn small" href={link.url} target="_blank" rel="noreferrer">
                <Data>{link.name}</Data>
              </a>
            ))}
          </Row>
        </Card>
      )}

      {shown("stats") && (
        <>
          <Grid min={10}>
          <StatTile label={t("Projects")} value={<Num value={data.total_projects} />} />
          <StatTile label={t("Invoices")} value={<Num value={data.total_invoices} />} />
          <StatTile label={t("Time Entries")} value={<Num value={data.total_time_entries} />} />
          <StatTile label={t("Total Hours")} value={<Hours hours={data.total_hours} />} />
          <StatTile label={t("Total Invoiced")} value={<Money value={data.total_invoice_amount} currency={data.display_currency} />} />
          <StatTile tone="good" label={t("Paid")} value={<Money value={data.paid_invoice_amount} currency={data.display_currency} />} />
          <StatTile tone="warn" label={t("Outstanding")} value={<Money value={data.unpaid_invoice_amount} currency={data.display_currency} />} />
          </Grid>
          {data.overpaid_invoice_amount > 0 && (
            <p role="status">{t("Paid more than the bill: {amount}", { amount: formatMoney(data.overpaid_invoice_amount, data.display_currency) })}</p>
          )}
        </>
      )}

      {shown("pending_actions") && (
        <Card title={t("Pending actions")}>
          <Grid min={12}>
            <Row between>
              <span>{t("Approvals waiting for you")}</span>
              <Link to="/client-portal/approvals"><Badge tone={data.pending_approvals_count ? "warn" : "neutral"}>{<Num value={data.pending_approvals_count} />}</Badge></Link>
            </Row>
            <Row between>
              <span>{t("Unread notifications")}</span>
              <Link to="/client-portal/notifications"><Badge tone={data.unread_notifications_count ? "info" : "neutral"}>{<Num value={data.unread_notifications_count} />}</Badge></Link>
            </Row>
            <Row between>
              <span>{t("Unread messages")}</span>
              <Link to="/client-portal/messages"><Badge tone={data.unread_messages_count ? "info" : "neutral"}>{<Num value={data.unread_messages_count} />}</Badge></Link>
            </Row>
          </Grid>
        </Card>
      )}

      {shown("projects") && (
        <Card title={t("Projects")} actions={<LinkButton to="/client-portal/projects" small>{t("All projects")}</LinkButton>}>
          {data.projects.length === 0 ? (
            <p className="muted">{t("No active projects yet.")}</p>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Project")}</th>
                    <th scope="col" className="end">{t("Total Hours")}</th>
                    <th scope="col" className="end">{t("Time Entries")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.projects.map((project) => (
                    <tr key={project.id}>
                      <td data-label={t("Project")}><Link to={`/client-portal/time-entries?project_id=${project.id}`}><Data>{project.name}</Data></Link></td>
                      <td data-label={t("Total Hours")} className="end"><Hours hours={project.total_hours} /></td>
                      <td data-label={t("Time Entries")} className="end"><Num value={project.entry_count} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}

      {shown("invoices") && (
        <Card title={t("Recent invoices")} actions={<LinkButton to="/client-portal/invoices" small>{t("All invoices")}</LinkButton>}>
          {data.invoices.length === 0 ? (
            <p className="muted">{t("No invoices yet.")}</p>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Invoice Number")}</th>
                    <th scope="col">{t("Due Date")}</th>
                    <th scope="col" className="end">{t("Amount")}</th>
                    <th scope="col">{t("Status")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.invoices.slice(0, 5).map((invoice) => (
                    <tr key={invoice.id}>
                      <td data-label={t("Invoice Number")}><Link to={`/client-portal/invoices/${invoice.id}`}><Data>{invoice.display_number}</Data></Link></td>
                      <td data-label={t("Due Date")}><DateText value={invoice.due_date} /></td>
                      <td data-label={t("Amount")} className="end"><Money value={invoice.total_amount} currency={invoice.currency_code} /></td>
                      <td data-label={t("Status")}><Badge tone={invoiceTone(invoice)}>{invoiceStatusLabel(invoice)}</Badge></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}

      {shown("time_entries") && (
        <Card title={t("Recent time entries")} actions={<LinkButton to="/client-portal/time-entries" small>{t("All time entries")}</LinkButton>}>
          {data.recent_time_entries.length === 0 ? (
            <p className="muted">{t("No recent time entries.")}</p>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Date")}</th>
                    <th scope="col">{t("Project")}</th>
                    <th scope="col">{t("User")}</th>
                    <th scope="col" className="end">{t("Duration")}</th>
                    <th scope="col">{t("Description")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.recent_time_entries.slice(0, 10).map((entry) => (
                    <tr key={entry.id}>
                      <td data-label={t("Date")}><DateText value={entry.work_date} /></td>
                      <td data-label={t("Project")}><Data>{entry.project_name ?? ""}</Data></td>
                      <td data-label={t("User")}><Data>{entry.user_name ?? ""}</Data></td>
                      <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                      <td data-label={t("Description")}><Data>{entry.notes ?? "—"}</Data></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}

      <Card title={t("Summary")}>
        <Facts
          items={[
            [t("Projects"), <Num key="p" value={data.total_projects} />],
            [t("Hours by project"), <Data key="h">{data.project_hours.map((p) => `${p.project_name}: ${p.hours}`).join(", ") || "—"}</Data>],
          ]}
        />
      </Card>

      <Dialog
        title={t("Customize dashboard")}
        open={open}
        onClose={() => setOpen(false)}
        actions={
          <>
            <Button onClick={() => setOpen(false)}>{t("Cancel")}</Button>
            <Button variant="primary" disabled={saving} aria-busy={saving} onClick={() => void save()}>
              {saving ? t("Saving...") : t("Save")}
            </Button>
          </>
        }
      >
        <Stack gap="small">
          <p className="muted">{t("Choose which widgets to show and their order.")}</p>
          {problem && <div className="error-box" role="alert">{problem}</div>}
          {WIDGETS.map((widget) => (
            <label key={widget.id} className="check">
              <input
                type="checkbox"
                checked={chosen.includes(widget.id)}
                onChange={(e) => setChosen(e.target.checked ? [...chosen, widget.id] : chosen.filter((id) => id !== widget.id))}
              />
              <span>{t(widget.label)}</span>
            </label>
          ))}
        </Stack>
      </Dialog>
    </Stack>
  );
}
