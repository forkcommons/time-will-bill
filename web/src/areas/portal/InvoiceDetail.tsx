import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Badge, Button, Card, Data, DateText, ErrorBox, Facts, Loading, Money, Num, PageHead, Row, Stack, formatMoney, t, useToast,
} from "../../kit";
import { PortalNav, invoiceStatusLabel, invoiceTone, portalApi } from "./parts.tsx";
import type { InvoiceReply, PayInfo } from "./types/index.ts";

export default function PortalInvoiceDetail() {
  const { id = "" } = useParams();
  const toast = useToast();
  const query = useQuery({ queryKey: ["portal", "invoices", "one", id], queryFn: () => api.get<InvoiceReply>(`${portalApi}/invoices/${encodeURIComponent(id)}`) });
  const payQuery = useQuery({
    queryKey: ["portal", "invoices", "pay", id],
    queryFn: () => api.get<PayInfo>(`${portalApi}/invoices/${encodeURIComponent(id)}/pay`),
  });
  const [payError, setPayError] = useState<string | null>(null);
  if (query.isError) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("Invoice Details")} back={{ to: "/client-portal/invoices", label: t("Invoices") }} />
        <Loading />
      </Stack>
    );
  }
  const inv = query.data.invoice;
  const money = (value: number | null, rate = false) => <Money value={value} currency={inv.currency_code} rate={rate} />;
  const pay = async () => {
    setPayError(null);
    try {
      const reply = await api.post<{ success: boolean; url: string | null; message: string | null }>(`${portalApi}/invoices/${encodeURIComponent(id)}/checkout`, {});
      if (reply.success && reply.url) {
        window.location.assign(reply.url);
        return;
      }
      const text = reply.message ?? t("Payment could not be started.");
      setPayError(text);
      toast(text, { tone: "bad" });
    } catch (e) {
      setPayError((e as Error).message);
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={inv.display_number}
        raw
        sub={t("Invoice Details")}
        back={{ to: "/client-portal/invoices", label: t("Invoices") }}
        actions={<a className="btn" href={`${portalApi}/invoices/${inv.id}/pdf`} download>{t("Download PDF")}</a>}
      />
      <Card title={t("Invoice Details")}>
        <Stack>
          <Facts
            items={[
              [t("Client"), <Data key="c">{inv.client_name}</Data>],
              [t("Status"), <Badge key="s" tone={invoiceTone(inv)}>{invoiceStatusLabel(inv)}</Badge>],
              [t("Issue Date"), <DateText key="i" value={inv.issue_date} />],
              [t("Due Date"), <DateText key="d" value={inv.due_date} />],
              [t("Currency"), <Data key="cu">{inv.currency_code}</Data>],
            ]}
          />
          {inv.is_overdue && <p className="muted">{t("This invoice is {days} days overdue.", { days: inv.days_overdue })}</p>}
          {inv.client_email && <p className="muted" data-raw="">{inv.client_email}</p>}
          {inv.client_address && <p className="muted" data-raw="" style={{ whiteSpace: "pre-wrap" }}>{inv.client_address}</p>}
        </Stack>
      </Card>
      {inv.items.length > 0 && (
        <Card title={t("Invoice Items")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Description")}</th>
                  <th scope="col" className="end">{t("Quantity")}</th>
                  <th scope="col" className="end">{t("Unit Price")}</th>
                  <th scope="col" className="end">{t("Total")}</th>
                </tr>
              </thead>
              <tbody>
                {inv.items.map((item) => (
                  <tr key={item.id}>
                    <td data-label={t("Description")}><Data>{item.description}</Data></td>
                    <td data-label={t("Quantity")} className="end"><Num value={item.quantity} decimals={2} /></td>
                    <td data-label={t("Unit Price")} className="end">{money(item.unit_price, true)}</td>
                    <td data-label={t("Total")} className="end">{money(item.total_amount)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
      <Card title={t("Summary")}>
        <Stack gap="small">
          <Row between><span>{t("Subtotal")}</span><span>{money(inv.subtotal)}</span></Row>
          {inv.tax_lines.map((line, index) => (
            <Row key={index} between>
              <span>
                {line.kind === "second" ? t("Second tax") : t("Tax")} <span data-fmt="">({line.rate_text}%)</span>
              </span>
              <span>{money(line.amount)}</span>
            </Row>
          ))}
          <Row between><strong>{t("Total")}</strong><strong>{money(inv.total_amount)}</strong></Row>
          {inv.amount_paid > 0 && <Row between><span>{t("Paid")}</span><span>{money(inv.amount_paid)}</span></Row>}
          {inv.overpaid_amount > 0 && (
            <Row between>
              <strong>{t("Paid more than the bill: {amount}", { amount: formatMoney(inv.overpaid_amount, inv.currency_code) })}</strong>
            </Row>
          )}
          {inv.payment_status !== "fully_paid" && (
            <Row between><strong>{t("Outstanding")}</strong><strong>{money(inv.outstanding_amount)}</strong></Row>
          )}
          {inv.late_fee_amount > 0 && <Row between><span>{t("Late fee")}</span><span>{money(inv.late_fee_amount)}</span></Row>}
          {inv.discount_amount > 0 && <Row between><span>{t("Discount")}</span><span>{money(inv.discount_amount)}</span></Row>}
        </Stack>
      </Card>
      {inv.notes && (
        <Card title={t("Notes")}><p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{inv.notes}</p></Card>
      )}
      {inv.terms && (
        <Card title={t("Terms")}><p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{inv.terms}</p></Card>
      )}
      {inv.payment_status !== "fully_paid" && (
        <Card title={t("Payment")}>
          <Stack gap="small">
            {payQuery.data && !payQuery.data.payable && <p className="muted">{payQuery.data.message}</p>}
            {payQuery.data?.payable && (
              <>
                <p className="muted">{t("Pay this invoice online with {provider}.", { provider: payQuery.data.provider ?? "" })}</p>
                <div><Button variant="primary" onClick={() => void pay()}>{t("Pay Invoice")}</Button></div>
              </>
            )}
            {payError && <div className="error-box" role="alert"><span data-raw="">{payError}</span></div>}
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
