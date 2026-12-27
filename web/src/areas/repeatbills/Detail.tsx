import { useState, type CSSProperties, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Badge, Button, Card, Data, DateText, Dialog, EmptyState, ErrorBox, Facts, LinkButton, Loading, Money, Num, PageHead, Stack, t, tn, useLive, useToast } from "../../kit";
import { API, billStatusLabel, scheduleText, StatusBadge } from "./parts.tsx";
import type { GeneratedBill, RecurringInvoice } from "./types/index.ts";

export default function RecurringInvoiceDetail() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const item = useQuery({
    queryKey: ["recurring-invoices", "one", id],
    queryFn: () => api.get<{ recurring_invoice: RecurringInvoice }>(`${API}/${id}`),
  });
  const bills = useQuery({
    queryKey: ["recurring-invoices", "bills", id],
    queryFn: () => api.get<{ invoices: GeneratedBill[] }>(`${API}/${id}/invoices`),
  });
  useLive("recurring_invoice.", () => {
    void item.refetch();
    void bills.refetch();
  });
  if (item.isPending) return <Loading />;
  if (item.error) return <ErrorBox error={item.error} retry={() => void item.refetch()} />;
  const ri = item.data.recurring_invoice;
  const generate = async () => {
    try {
      const reply = await api.post<{ invoice_id: number; invoice_number: string }>(`${API}/${ri.id}/generate`, { force: true });
      setAsking(false);
      await client.invalidateQueries({ queryKey: ["recurring-invoices"] });
      toast(t("Invoice {number} generated successfully", { number: reply.invoice_number }));
      await navigate(`/invoices/${reply.invoice_id}`);
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Failed to generate invoice"), { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={ri.name}
        raw
        sub={t("Recurring Invoice Template")}
        back={{ to: "/recurring-invoices", label: t("Recurring Invoices") }}
        actions={
          <>
            <LinkButton to={`/recurring-invoices/${ri.id}/edit`}>{t("Edit")}</LinkButton>
            <Button variant="primary" onClick={() => setAsking(true)}>{t("Generate Now")}</Button>
          </>
        }
      />
      <div className="grid" style={{ "--min": "20rem" } as CSSProperties}>
        <Card title={t("Template Details")}>
          <Facts
            items={[
              [t("Project"), ri.project_name ? <Data>{ri.project_name}</Data> : <span className="muted">—</span>],
              [t("Client"), <Data>{ri.client_name}</Data>],
              [t("Frequency"), scheduleText(ri)],
              [t("Next Run Date"), <DateText value={ri.next_run_date} />],
              ...(ri.end_date ? ([[t("End Date"), <DateText value={ri.end_date} />]] as [string, ReactNode][]) : []),
              [t("Status"), <StatusBadge active={ri.is_active} />],
            ]}
          />
        </Card>
        <Card title={t("Invoice Settings")}>
          <Facts
            items={[
              [t("Due Date (Days)"), tn("{count} day from issue date", "{count} days from issue date", ri.due_date_days)],
              [t("Tax Rate"), <><Num value={ri.tax_rate} />%</>],
              ...(ri.tax2_rate !== null
                ? ([[
                    t("Second tax"),
                    <>
                      <Num value={ri.tax2_rate} />%{" "}
                      <span className="muted">
                        {ri.tax2_compound ? t("on the price plus the first tax") : t("on the price")}
                      </span>
                    </>,
                  ]] as [string, ReactNode][])
                : []),
              [t("Currency"), <Data>{ri.currency_code}</Data>],
              [t("Auto Send"), ri.auto_send ? t("Yes") : t("No")],
              [t("Auto Include Time Entries"), ri.auto_include_time_entries ? t("Yes") : t("No")],
              ...(ri.last_generated_at
                ? ([[t("Last Generated"), <DateText value={ri.last_generated_at} />]] as [string, ReactNode][])
                : []),
            ]}
          />
        </Card>
      </div>
      {ri.notes && (
        <Card title={t("Notes")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{ri.notes}</p>
        </Card>
      )}
      {ri.terms && (
        <Card title={t("Terms")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{ri.terms}</p>
        </Card>
      )}
      <Card title={t("Recently Generated Invoices")}>
        {bills.isPending && <Loading />}
        <ErrorBox error={bills.error} retry={() => void bills.refetch()} />
        {bills.data && bills.data.invoices.length === 0 && (
          <EmptyState title={t("No invoices generated yet")} text={t("Use Generate Now to make the first invoice from this template.")} />
        )}
        {bills.data && bills.data.invoices.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Invoice Number")}</th>
                <th scope="col">{t("Issue Date")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
                <th scope="col">{t("Status")}</th>
                <th scope="col">{t("Actions")}</th>
              </tr>
            </thead>
            <tbody>
              {bills.data.invoices.map((bill) => (
                <tr key={bill.id}>
                  <td data-label={t("Invoice Number")}><LinkButton to={`/invoices/${bill.id}`} small>{bill.invoice_number}</LinkButton></td>
                  <td data-label={t("Issue Date")}><DateText value={bill.issue_date} /></td>
                  <td data-label={t("Amount")} className="end"><Money value={bill.total_amount} currency={bill.currency_code} /></td>
                  <td data-label={t("Status")}><Badge tone="info">{billStatusLabel(bill.status)}</Badge></td>
                  <td data-label={t("Actions")}><LinkButton to={`/invoices/${bill.id}`} small>{t("View")}</LinkButton></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Dialog
        open={asking}
        title={t("Generate Now")}
        onClose={() => setAsking(false)}
        actions={
          <>
            <Button onClick={() => setAsking(false)}>{t("Cancel")}</Button>
            <Button variant="primary" onClick={() => void generate()}>{t("Generate Now")}</Button>
          </>
        }
      >
        <p>{t("Generate an invoice from this recurring template now?")}</p>
      </Dialog>
    </Stack>
  );
}
