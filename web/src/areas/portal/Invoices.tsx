import { useQuery } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import { api, Badge, Card, Data, DateText, ErrorBox, Loading, Money, PageHead, Stack, Tabs, formatMoney, t } from "../../kit";
import { PortalNav, invoiceStatusLabel, invoiceTone, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { InvoicesReply } from "./types/index.ts";

const FILTERS = ["all", "paid", "unpaid", "overdue"] as const;

function filterLabel(id: string): string {
  if (id === "paid") return t("Paid");
  if (id === "unpaid") return t("Unpaid");
  if (id === "overdue") return t("Overdue");
  return t("All");
}

export default function PortalInvoices() {
  const [params, setParams] = useSearchParams();
  const status = FILTERS.find((f) => f === params.get("status")) ?? "all";
  const query = useQuery({
    queryKey: ["portal", "invoices", status],
    queryFn: () => api.get<InvoicesReply>(`${portalApi}/invoices`, { status }),
  });
  useLive("invoice.", () => void query.refetch());
  const list = query.data?.invoices ?? [];
  const change = (next: string) => setParams(next === "all" ? {} : { status: next }, { replace: true });
  const table = (
    <>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && list.length === 0 && (
        <p className="muted">
          {status === "paid" ? t("No paid invoices") : status === "unpaid" ? t("No unpaid invoices") : status === "overdue" ? t("No overdue invoices") : t("No invoices found")}
        </p>
      )}
      {list.length > 0 && (
        <Card>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Invoice Number")}</th>
                  <th scope="col">{t("Issue Date")}</th>
                  <th scope="col">{t("Due Date")}</th>
                  <th scope="col" className="end">{t("Amount")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {list.map((invoice) => (
                  <tr key={invoice.id}>
                    <td data-label={t("Invoice Number")}><Link to={`/client-portal/invoices/${invoice.id}`}><strong data-raw="">{invoice.display_number}</strong></Link></td>
                    <td data-label={t("Issue Date")}><DateText value={invoice.issue_date} /></td>
                    <td data-label={t("Due Date")}>
                      <DateText value={invoice.due_date} />
                      {invoice.is_overdue && <span className="muted"> ({t("{days} days overdue", { days: invoice.days_overdue })})</span>}
                    </td>
                    <td data-label={t("Amount")} className="end">
                      <Money value={invoice.total_amount} currency={invoice.currency_code} />
                      {invoice.overpaid_amount > 0 && (
                        <div className="muted">{t("Paid more than the bill: {amount}", { amount: formatMoney(invoice.overpaid_amount, invoice.currency_code) })}</div>
                      )}
                    </td>
                    <td data-label={t("Status")}><Badge tone={invoiceTone(invoice)}>{invoiceStatusLabel(invoice)}</Badge></td>
                    <td data-label={t("Actions")}><Link to={`/client-portal/invoices/${invoice.id}`} className="btn small">{t("View")}</Link></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </>
  );
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Invoices")} sub={t("Your invoices and their payments")} back={{ to: "/client-portal", label: t("Dashboard") }} />
      <Tabs
        label={t("Filter invoices")}
        value={status}
        onChange={change}
        tabs={FILTERS.map((id) => ({ id, label: filterLabel(id) }))}
      />
      {table}
      {query.data && (
        <p className="muted">
          <Data>{query.data.invoices.length}</Data> {t("invoices shown")}
        </p>
      )}
    </Stack>
  );
}
