// Pieces that the report builder screens share: the report renderer and the share dialog.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  BarChart,
  Button,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Grid,
  Hours,
  Loading,
  Money,
  Num,
  PieChart,
  Row,
  Stack,
  StatTile,
  t,
  useToast,
  type Values,
} from "../../kit";
import type { ReportData, SavedView, SavedViewItem, ShareLinkView } from "./types/index.ts";

export const builderApi = "/api/v1/reports/builder";

export interface ReportConfig {
  data_source?: string | null;
  components?: string[];
  filters?: Record<string, unknown>;
  columns?: string[];
  grouping?: Record<string, unknown>;
}

export type Row = Record<string, unknown>;

export function asRow(value: unknown): Row {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Row) : {};
}

export function asRows(data: ReportData | null | undefined): Row[] {
  return (data?.data ?? []).map(asRow);
}

export function asSummary(data: ReportData | null | undefined): Row {
  return asRow(data?.summary ?? {});
}

const COLUMN_LABELS: Record<string, string> = {
  id: "ID",
  date: "Date",
  project: "Project",
  client: "Client",
  salesman: "Salesman",
  user: "User",
  duration: "Duration",
  notes: "Notes",
  billable: "Billable",
  paid: "Paid",
  title: "Title",
  category: "Category",
  amount: "Amount",
  total_amount: "Total amount",
  currency_code: "Currency",
  status: "Status",
  vendor: "Vendor",
  invoice_number: "Invoice number",
  issue_date: "Issue date",
  due_date: "Due date",
  client_name: "Client name",
  project_name: "Project",
  user_name: "User",
  is_paid: "Paid",
  name: "Name",
  total_hours: "Total hours",
  duration_hours: "Hours",
  work_date: "Date",
  billable_hours: "Billable hours",
  non_billable_hours: "Non-billable hours",
  entry_count: "Entries",
  key: "Key",
  name_display: "Name",
  group_by: "Group by",
};

const SUMMARY_LABELS: Record<string, string> = {
  total_entries: "Total entries",
  total_hours: "Total hours",
  unpaid_only: "Unpaid only",
  total_projects: "Total projects",
  total_expenses: "Total expenses",
  total_amount: "Total amount",
  total_invoices: "Total invoices",
  billable_hours: "Billable hours",
  non_billable_hours: "Non-billable hours",
  limit: "Limit",
};

const MONEY_KEYS = new Set(["amount", "total_amount", "subtotal", "tax_amount", "unit_price", "hourly_rate", "budget_amount", "estimated_cost", "total_project_value", "budget_consumed_amount", "total_costs", "total_billable_costs"]);
const HOURS_KEYS = new Set(["duration", "duration_hours", "hours", "total_hours", "billable_hours", "non_billable_hours", "estimated_hours"]);
const DATE_KEYS = new Set(["date", "issue_date", "due_date", "expense_date", "work_date", "payment_date"]);
const BOOL_KEYS = new Set(["billable", "paid", "is_paid", "is_active", "is_fixed_fee", "is_archived"]);

function columnLabel(key: string) {
  const label = COLUMN_LABELS[key];
  return label ? t(label) : <Data>{key}</Data>;
}

function Cell({ name, value }: { name: string; value: unknown }) {
  if (value === null || value === undefined || value === "") return <span className="muted">—</span>;
  if (MONEY_KEYS.has(name) && (typeof value === "number" || typeof value === "string")) {
    return <Money value={value} />;
  }
  if (HOURS_KEYS.has(name) && typeof value === "number") return <Hours hours={value} />;
  if (DATE_KEYS.has(name) && typeof value === "string") return <DateText value={value} />;
  if (BOOL_KEYS.has(name) && typeof value === "boolean") return <>{value ? t("Yes") : t("No")}</>;
  if (typeof value === "object") return <Data>{JSON.stringify(value)}</Data>;
  return <Data>{String(value)}</Data>;
}

export function ReportTable({ rows }: { rows: Row[] }) {
  if (!rows.length) return <p className="muted">{t("No data found for the selected filters")}</p>;
  const columns = Object.keys(rows[0] ?? {});
  return (
    <div className="table-wrap">
      <table className="cards">
        <thead>
          <tr>
            {columns.map((col) => (
              <th key={col} scope="col">{columnLabel(col)}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, index) => (
            <tr key={index}>
              {columns.map((col) => (
                <td key={col} data-label={COLUMN_LABELS[col] ?? col}>
                  <Cell name={col} value={row[col]} />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function SummaryValue({ name, value }: { name: string; value: unknown }) {
  if (value === null || value === undefined) return <span className="muted">—</span>;
  if (typeof value === "boolean") {
    return MONEY_KEYS.has(name) ? <span className="muted">—</span> : <>{value ? t("Yes") : t("No")}</>;
  }
  if (MONEY_KEYS.has(name) && (typeof value === "number" || typeof value === "string")) return <Money value={value} />;
  if (HOURS_KEYS.has(name) && typeof value === "number") return <Hours hours={value} />;
  if (typeof value === "number") return <Num value={value} />;
  return <Data>{String(value)}</Data>;
}

export function ReportSummary({ summary }: { summary: Row }) {
  const entries = Object.entries(summary);
  if (!entries.length) return <p className="muted">{t("No summary data available.")}</p>;
  const byClient = summary.by_client && typeof summary.by_client === "object" ? (summary.by_client as Row) : null;
  const scalar = entries.filter(([key, value]) => key !== "by_client" && value !== null && typeof value !== "object");
  return (
    <Stack gap="small">
      {scalar.length > 0 && (
        <Grid min={10}>
          {scalar.map(([key, value]) => {
            const label = SUMMARY_LABELS[key];
            return (
              <StatTile
                key={key}
                label={label ? t(label) : key}
                value={<SummaryValue name={key} value={value} />}
              />
            );
          })}
        </Grid>
      )}
      {byClient && Object.keys(byClient).length > 0 && (
        <div>
          <h4>{t("Summary by Client")}</h4>
          <Stack gap="small">
            {Object.entries(byClient).map(([clientName, info]) => {
              const row = asRow(info);
              return (
                <Row key={clientName} between>
                  <Data>{clientName}</Data>
                  <Hours hours={Number(row.hours ?? 0)} />
                </Row>
              );
            })}
          </Stack>
        </div>
      )}
    </Stack>
  );
}

function chartData(rows: Row[]): { categories: string[]; values: number[]; kind: "hours" | "money" } | null {
  if (!rows.length) return null;
  const first = rows[0] ?? {};
  const categoryKeys = ["date", "project", "client", "name", "category", "invoice_number", "title", "status", "user"];
  const valueKeys = ["duration", "total_hours", "hours", "duration_hours", "amount", "total_amount"];
  const catKey = categoryKeys.find((key) => key in first);
  const valueKey = valueKeys.find((key) => key in first);
  if (!catKey || !valueKey) return null;
  const sums = new Map<string, number>();
  for (const row of rows) {
    const category = String(row[catKey] ?? "");
    const value = Number(row[valueKey] ?? 0);
    if (!Number.isFinite(value)) continue;
    sums.set(category, (sums.get(category) ?? 0) + value);
  }
  if (!sums.size) return null;
  return {
    categories: [...sums.keys()],
    values: [...sums.values()],
    kind: HOURS_KEYS.has(valueKey) || valueKey === "duration" ? "hours" : "money",
  };
}

export function ReportChart({ rows, kind }: { rows: Row[]; kind: "bar" | "doughnut" }) {
  const chart = chartData(rows);
  if (!chart) return <p className="muted">{t("No data available for chart.")}</p>;
  const series = [{ name: chart.kind === "hours" ? t("Hours") : t("Amount"), values: chart.values }];
  if (kind === "doughnut") {
    return <PieChart label={t("Chart")} categories={chart.categories} series={series} />;
  }
  return <BarChart label={t("Chart")} categories={chart.categories} series={series} />;
}

export function ReportBody({ config, data }: { config: ReportConfig; data: ReportData | null | undefined }) {
  const components = Array.isArray(config.components) ? config.components : [];
  const rows = asRows(data);
  const summary = asSummary(data);
  if (!components.length) {
    return (
      <EmptyState
        title={t("No components configured")}
        text={t("This report has no components configured. Please edit the report to add components.")}
      >
        <a className="btn" href="/reports/builder">{t("Edit Report")}</a>
      </EmptyState>
    );
  }
  return (
    <Stack gap="large">
      {components.map((component) => {
        if (component === "table") {
          return (
            <Stack key={component} gap="small">
              <h3>{t("Data Table")}</h3>
              <ReportTable rows={rows} />
            </Stack>
          );
        }
        if (component === "summary") {
          return (
            <Stack key={component} gap="small">
              <h3>{t("Summary")}</h3>
              <ReportSummary summary={summary} />
            </Stack>
          );
        }
        if (component === "chart" || component === "chart-bar" || component === "chart-doughnut") {
          return (
            <Stack key={component} gap="small">
              <h3>{component === "chart-doughnut" ? t("Doughnut Chart") : component === "chart-bar" ? t("Bar Chart") : t("Chart")}</h3>
              <ReportChart rows={rows} kind={component === "chart-doughnut" ? "doughnut" : "bar"} />
            </Stack>
          );
        }
        return null;
      })}
    </Stack>
  );
}

export function useSavedViews(enabled = true) {
  return useQuery({
    queryKey: ["ownreports", "saved"],
    queryFn: () => api.get<{ saved_views: SavedViewItem[] }>(`${builderApi}/saved`),
    enabled,
  });
}

export function ShareDialog({
  open,
  onClose,
  viewId,
  viewName,
}: {
  open: boolean;
  onClose: () => void;
  viewId: number;
  viewName?: string;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const saved = useSavedViews(open);
  const [created, setCreated] = useState<{ url: string; token: string } | null>(null);
  const [revoking, setRevoking] = useState<string | null>(null);
  const links: ShareLinkView[] =
    saved.data?.saved_views.find((item) => item.view.id === viewId)?.active_links ?? [];
  const fields = [
    {
      name: "expiry",
      label: t("Link expires"),
      type: "choice" as const,
      options: [
        { value: "7d", label: t("7 days") },
        { value: "30d", label: t("30 days") },
        { value: "never", label: t("Never") },
      ],
    },
    { name: "password", label: t("Password (optional)"), type: "password" as const, placeholder: t("Leave blank for no password") },
  ];
  const create = async (values: Values) => {
    const reply = await api.post<{ link: ShareLinkView; url: string }>(`${builderApi}/${viewId}/share`, {
      expiry: String(values.expiry),
      password: values.password ? String(values.password) : "",
    });
    setCreated({ url: reply.url, token: reply.link.token });
    await client.invalidateQueries({ queryKey: ["ownreports", "saved"] });
    toast(t("Share link created successfully"));
  };
  const copy = async () => {
    if (!created) return;
    try {
      await navigator.clipboard.writeText(created.url);
      toast(t("Link copied"));
    } catch {
      toast(t("Copy the link from the box."), { tone: "bad" });
    }
  };
  const revoke = async (token: string) => {
    await api.del(`${builderApi}/${viewId}/share/${token}`);
    await client.invalidateQueries({ queryKey: ["ownreports", "saved"] });
    toast(t("Share link revoked successfully"));
  };
  return (
    <Dialog open={open} title={t("Share Report")} onClose={onClose} wide>
      <Stack gap="small">
        {viewName && <p><Data>{viewName}</Data></p>}
        <p className="help">
          {t("Anyone with this link sees what you may see at the moment the link is opened: prices only when you may see prices, costs only when you may see costs, and rows only in your scope.")}
        </p>
        <Form
          fields={fields}
          values={{ expiry: "never", password: "" }}
          submitLabel={t("Create Link")}
          cancelLabel={t("Close")}
          onCancel={onClose}
          onSubmit={create}
        />
        {created && (
          <Stack gap="small">
            <label className="field">
              <span>{t("Share link")}</span>
              <input type="text" readOnly value={created.url} />
            </label>
            <Row>
              <Button variant="primary" onClick={() => void copy()}>{t("Copy")}</Button>
            </Row>
          </Stack>
        )}
        <ErrorBox error={saved.error} retry={() => void saved.refetch()} />
        {saved.isPending && <Loading />}
        {links.length > 0 && (
          <Stack gap="small">
            <h4>{t("Active links")}</h4>
            {links.map((link) => (
              <Row key={link.token} between>
                <span>
                  <Data>{link.token.slice(0, 8)}…</Data> · {t("{count} views", { count: link.view_count })}
                </span>
                <Button small variant="danger" onClick={() => setRevoking(link.token)}>{t("Revoke")}</Button>
              </Row>
            ))}
          </Stack>
        )}
      </Stack>
      <ConfirmDelete
        open={revoking !== null}
        title={t("Revoke this share link?")}
        lost={t("This share link will stop working. Links already sent will not open again.")}
        label={t("Revoke")}
        onClose={() => setRevoking(null)}
        onDelete={() => (revoking ? revoke(revoking) : undefined)}
      />
    </Dialog>
  );
}

export function scopeLabel(scope: string): string {
  if (scope === "team") return t("Team");
  if (scope === "public") return t("Public");
  return t("Private");
}

export function viewConfig(view: SavedView): ReportConfig {
  return (typeof view.config === "object" && view.config !== null ? view.config : {}) as unknown as ReportConfig;
}
