import { Link } from "react-router";
import { api, Card, Data, DataTable, DateText, LinkButton, Money, PageHead, Stack, t, type Page } from "../../kit";
import { creditsApi, StatusBadge } from "./parts.tsx";
import type { CreditNoteView } from "./types/index.ts";

export default function CreditNoteList() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Credit Notes")}
        sub={t("Credit notes written against bills")}
        actions={<LinkButton to="/credit-notes/new" variant="primary">{t("New Credit Note")}</LinkButton>}
      />
      <Card>
        <DataTable<CreditNoteView>
          id="credit-notes"
          load={(params) => api.get<Page<CreditNoteView>>(creditsApi, params)}
          rowLink={(note) => `/credit-notes/${note.id}`}
          columns={[
            { id: "credit_number", label: t("Number"), sort: true, render: (note) => <Data>{note.credit_number}</Data> },
            {
              id: "invoice_number",
              label: t("Invoice"),
              render: (note) => (
                <Link to={`/invoices/${note.invoice_id}`}>
                  <Data>{note.invoice_number}</Data>
                </Link>
              ),
            },
            { id: "client_name", label: t("Client"), render: (note) => <Data>{note.client_name}</Data> },
            { id: "status", label: t("Status"), sort: true, render: (note) => <StatusBadge status={note.status} /> },
            { id: "issue_date", label: t("Issue date"), render: (note) => <DateText value={note.issue_date} /> },
            { id: "total_amount", label: t("Total"), sort: true, end: true, render: (note) => <Money value={note.total_amount} currency={note.currency_code} /> },
          ]}
          empty={{
            title: t("No credit notes yet"),
            text: t("Create a credit note against a bill to lower what the client owes."),
            action: <LinkButton to="/credit-notes/new" variant="primary">{t("New Credit Note")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
