import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DataTable,
  DateText,
  LinkButton,
  Money,
  PageHead,
  Stack,
  Tabs,
  t,
  useToast,
} from "../../kit";
import { bankApi, matchStatuses, statusWord } from "./parts.tsx";
import type { ConfirmReply, IgnoreReply, QueueItem, QueueReply } from "./types/index.ts";

function Suggestions({ row }: { row: QueueItem }) {
  if (row.match_status !== "pending") {
    if (row.matched_invoice_id !== null) {
      return <Data>{t("Invoice #{id}", { id: row.matched_invoice_id })}</Data>;
    }
    return <span className="muted">—</span>;
  }
  if (!row.suggestions.length) return <span className="muted">{t("No matches")}</span>;
  return (
    <ul>
      {row.suggestions.map((suggestion) => (
        <li key={suggestion.invoice_id}>
          <Data>{suggestion.invoice_number}</Data> — <Money value={suggestion.outstanding_amount} currency={suggestion.currency} />{" "}
          <span className="muted">({t("score {score}", { score: suggestion.score })})</span>
        </li>
      ))}
    </ul>
  );
}

function RowActions({ row }: { row: QueueItem }) {
  const client = useQueryClient();
  const toast = useToast();
  const [chosen, setChosen] = useState("");
  if (row.match_status !== "pending") {
    return (
      <Badge tone={row.match_status === "matched" ? "good" : "neutral"}>{statusWord(row.match_status)}</Badge>
    );
  }
  const confirm = async () => {
    if (!chosen) return;
    try {
      await api.post<ConfirmReply>(`${bankApi}/transactions/${row.id}/confirm`, { invoice_id: Number(chosen) });
      toast(t("Payment recorded and transaction matched"));
      await client.invalidateQueries({ predicate: (q) => typeof q.queryKey[0] === "string" && q.queryKey[0].startsWith("bank") });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const ignore = async () => {
    try {
      await api.post<IgnoreReply>(`${bankApi}/transactions/${row.id}/ignore`, {});
      toast(t("Transaction ignored"));
      await client.invalidateQueries({ predicate: (q) => typeof q.queryKey[0] === "string" && q.queryKey[0].startsWith("bank") });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="small">
      <label className="field">
        <span>{t("Invoice")}</span>
        <select
          aria-label={t("Select invoice")}
          value={chosen}
          onChange={(event) => setChosen(event.target.value)}
        >
          <option value="">{t("Select invoice")}</option>
          {row.suggestions.map((suggestion) => (
            <option key={suggestion.invoice_id} value={String(suggestion.invoice_id)}>
              {suggestion.invoice_number}
            </option>
          ))}
        </select>
      </label>
      <div className="row">
        <Button small variant="primary" disabled={!chosen} onClick={() => void confirm()}>
          {t("Confirm")}
        </Button>
        <Button small onClick={() => void ignore()}>
          {t("Ignore")}
        </Button>
      </div>
    </Stack>
  );
}

function Queue({ status }: { status: string }) {
  return (
    <DataTable<QueueItem>
      id={`bank-${status}`}
      search={false}
      load={async () => {
        const reply = await api.get<QueueReply>(`${bankApi}/transactions`, { status });
        return { items: reply.transactions, total: reply.total, page: 1, per_page: 100 };
      }}
      rowKey={(row) => row.id}
      columns={[
        { id: "booking_date", label: t("Date"), render: (row) => <DateText value={row.booking_date} /> },
        {
          id: "amount",
          label: t("Amount"),
          end: true,
          render: (row) => <Money value={row.amount} currency={row.currency} />,
        },
        { id: "counterparty", label: t("Counterparty"), render: (row) => <Data>{row.counterparty ?? "—"}</Data> },
        { id: "reference", label: t("Reference"), render: (row) => <Data>{row.reference ?? "—"}</Data> },
        { id: "suggestions", label: t("Suggestions"), render: (row) => <Suggestions row={row} /> },
        { id: "actions", label: t("Actions"), render: (row) => <RowActions row={row} /> },
      ]}
      empty={{
        title: t("No transactions in this queue."),
        text: t("Upload a bank statement to import lines, or choose another status."),
        action: (
          <LinkButton to="/payments/reconciliation/upload" variant="primary">
            {t("Upload Statement")}
          </LinkButton>
        ),
      }}
    />
  );
}

export default function BankReconciliation() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Bank Reconciliation")}
        sub={t("Match imported bank lines to open invoices")}
        actions={
          <LinkButton to="/payments/reconciliation/upload" variant="primary">
            {t("Upload Statement")}
          </LinkButton>
        }
      />
      <Card>
        <Tabs
          label={t("Status")}
          tabs={matchStatuses().map((status) => ({
            id: status.id,
            label: status.label,
            content: <Queue status={status.id} />,
          }))}
        />
      </Card>
    </Stack>
  );
}
