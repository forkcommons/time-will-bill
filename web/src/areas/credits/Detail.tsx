import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { useSees,
  api, Badge, Button, Data, Card, ConfirmDelete, DateText, ErrorBox, Facts, Grid, LinkButton, Loading, Money, PageHead,
  Row, Stack, StatTile, t, useLive, useToast,
} from "../../kit";
import { creditsApi, StatusBadge } from "./parts.tsx";
import type { CreditNoteView } from "./types/index.ts";

export default function CreditNoteDetail() {
  const sees = useSees();
  const { id = "" } = useParams();
  const base = `${creditsApi}/${encodeURIComponent(id)}`;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState(false);
  const query = useQuery({ queryKey: ["credits", "one", id], queryFn: () => api.get<{ credit_note: CreditNoteView }>(base) });
  useLive("credit_note.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const note = query.data.credit_note;
  const draft = note.status === "draft";
  const issue = async () => {
    try {
      await api.post(`${base}/issue`, {});
      toast(t("Credit note issued"));
      await client.invalidateQueries({ queryKey: ["credits"] });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const remove = async () => {
    try {
      await api.del(base);
      toast(t("Credit note deleted"));
      await client.invalidateQueries({ queryKey: ["credits"] });
      await navigate("/credit-notes");
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
      throw error;
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Credit Note {number}", { number: note.credit_number })}
        back={{ to: "/credit-notes", label: t("Credit Notes") }}
        sub={<><Data>{note.client_name}</Data> · {t("Invoice")} <Data>{note.invoice_number}</Data></>}
        actions={
          <>
            <LinkButton to={`/invoices/${note.invoice_id}`}>{t("Back to Invoice")}</LinkButton>
            {sees.prices && <a className="btn" href={`${base}/pdf`} download>{t("PDF")}</a>}
            {sees.prices && <a className="btn" href={`${base}/ubl`} download>{t("UBL 381")}</a>}
            {sees.prices && <a className="btn" href={`${base}/fatturapa`} download>{t("FatturaPA TD04")}</a>}
            {draft && <Button variant="primary" onClick={() => void issue()}>{t("Issue")}</Button>}
            {draft && <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete")}</Button>}
          </>
        }
      />
      <Grid min={11}>
        <StatTile label={t("Subtotal")} value={<Money value={note.subtotal} currency={note.currency_code} />} />
        <StatTile label={t("Tax")} value={<Money value={note.tax_amount} currency={note.currency_code} />} />
        <StatTile label={t("Total credit")} value={<Money value={note.total_amount} currency={note.currency_code} />} />
      </Grid>
      <Card title={t("Details")}>
        <Facts items={[
          [t("Status"), <StatusBadge status={note.status} />],
          [t("Issue date"), note.issue_date ? <DateText value={note.issue_date} /> : <span className="muted">{t("Not issued yet")}</span>],
          [t("Currency"), <Data>{note.currency_code}</Data>],
          [t("Original invoice"), <LinkButton to={`/invoices/${note.invoice_id}`} small>{t("Open the bill")}</LinkButton>],
          [t("Reason"), note.reason ? <Data>{note.reason}</Data> : <span className="muted">—</span>],
        ]} />
      </Card>
      <Card title={t("Line items")}>
        {note.items.length === 0 && <p className="muted">{t("Amount-only credit (no line items).")}</p>}
        {note.items.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Description")}</th>
                  <th scope="col" className="end">{t("Qty")}</th>
                  <th scope="col" className="end">{t("Unit price")}</th>
                  <th scope="col" className="end">{t("Total")}</th>
                </tr>
              </thead>
              <tbody>
                {note.items.map((item) => (
                  <tr key={item.id}>
                    <td data-label={t("Description")}><Data>{item.description}</Data></td>
                    <td data-label={t("Qty")} className="end"><Data>{item.quantity}</Data></td>
                    <td data-label={t("Unit price")} className="end"><Money value={item.unit_price} currency={note.currency_code} rate /></td>
                    <td data-label={t("Total")} className="end"><Money value={item.total_amount} currency={note.currency_code} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <Card title={t("Totals")}>
        <Stack>
          <Row between><span>{t("Subtotal")}</span><Money value={note.subtotal} currency={note.currency_code} /></Row>
          {note.tax_lines.map((line, index) => (
            <Row key={index} between>
              <span>
                {line.kind === "second" ? t("Second tax") : t("Tax")} ({line.rate}%){line.compound ? ` ${t("(compound)")}` : ""}{" "}
                <span className="muted">{t("on")} <Money value={line.taxable} currency={note.currency_code} /></span>
              </span>
              <Money value={line.amount} currency={note.currency_code} />
            </Row>
          ))}
          <Row between>
            <strong>{t("Total credit")}</strong>
            <strong><Money value={note.total_amount} currency={note.currency_code} /></strong>
          </Row>
          {note.status === "issued" && <div><Badge tone="good">{t("Issued")}</Badge></div>}
        </Stack>
      </Card>
      <ConfirmDelete
        open={deleting}
        title={t("Delete credit note?")}
        lost={t("The credit note {number} and its lines are removed. What the bill still owes goes up again.", { number: note.credit_number })}
        label={t("Delete credit note")}
        onClose={() => setDeleting(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
