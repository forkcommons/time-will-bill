import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Data,
  DataTable,
  DateText,
  Dialog,
  Form,
  Money,
  PageHead,
  Stack,
  t,
  useToast,
  type BulkAction,
  type Filter,
  type Page,
  type Values,
} from "../../kit";
import { expensesApi, useChoices } from "./parts.tsx";
import type { Expense } from "./types/index.ts";

export default function ExpenseApprovals() {
  const client = useQueryClient();
  const toast = useToast();
  const choices = useChoices();
  const [rejecting, setRejecting] = useState<Expense | null>(null);

  const refresh = async () => client.invalidateQueries({ queryKey: ["expenses"] });
  const approve = async (expense: Expense) => {
    await api.post(`${expensesApi}/${expense.id}/approve`, {});
    toast(t("Expense approved successfully"));
    await refresh();
  };
  const reject = async (values: Values) => {
    if (!rejecting) return;
    await api.post(`${expensesApi}/${rejecting.id}/reject`, { rejection_reason: values.rejection_reason });
    toast(t("Expense rejected"));
    setRejecting(null);
    await refresh();
  };

  const filters: Filter[] = [
    {
      name: "user_id",
      label: t("Submitter"),
      options: (choices.data?.users ?? []).map((u) => ({ value: String(u.id), label: u.name })),
    },
    {
      name: "category",
      label: t("Category"),
      options: (choices.data?.categories ?? []).map((value) => ({ value, label: value })),
    },
    { name: "start_date", label: t("From"), type: "date" },
    { name: "end_date", label: t("To"), type: "date" },
  ];
  const actions: BulkAction[] = [
    {
      label: t("Approve selected"),
      run: async (ids) => {
        const reply = await api.post<{ approved: number; message: string }>(`${expensesApi}/bulk-approve`, {
          expense_ids: ids,
        });
        toast(reply.message);
      },
    },
  ];

  return (
    <Stack gap="large">
      <PageHead
        title={t("Expense Approvals")}
        sub={t("Review pending expense submissions")}
        back={{ to: "/expenses", label: t("Expenses") }}
      />
      <DataTable<Expense>
        id="expense_approvals"
        load={(params) => api.get<Page<Expense>>(`${expensesApi}/approvals`, params)}
        filters={filters}
        rowLink={(e) => `/expenses/${e.id}`}
        actions={actions}
        columns={[
          { id: "expense_date", label: t("Date"), sort: true, render: (e) => <DateText value={e.expense_date} /> },
          { id: "user", label: t("Submitter"), render: (e) => (e.user ? <Data>{e.user}</Data> : <span className="muted">—</span>) },
          { id: "title", label: t("Title"), sort: true, render: (e) => <Data>{e.title}</Data> },
          { id: "category", label: t("Category"), sort: true, render: (e) => <Data>{e.category}</Data> },
          {
            id: "amount",
            label: t("Amount"),
            sort: true,
            end: true,
            render: (e) => <Money value={e.total_amount} currency={e.currency_code} />,
          },
          {
            id: "receipt",
            label: t("Receipt"),
            render: (e) =>
              e.receipt_path ? (
                <a href={`${expensesApi}/${e.id}/receipt`} target="_blank" rel="noreferrer">
                  {t("View")}
                </a>
              ) : (
                <span className="muted">—</span>
              ),
          },
          {
            id: "actions",
            label: t("Actions"),
            render: (e) => (
              <div className="row">
                <Button small onClick={() => void approve(e)}>
                  {t("Approve")}
                </Button>
                <Button small variant="danger" onClick={() => setRejecting(e)}>
                  {t("Reject")}
                </Button>
              </div>
            ),
          },
        ]}
        empty={{
          title: t("No pending expenses"),
          text: t("New expense requests appear here for review."),
        }}
      />
      <Dialog open={rejecting !== null} title={t("Reject Expense")} onClose={() => setRejecting(null)}>
        <Form
          fields={[
            {
              name: "rejection_reason",
              label: t("Reason"),
              type: "textarea",
              required: true,
              placeholder: t("Explain why this expense is rejected"),
            },
          ]}
          submitLabel={t("Reject")}
          onCancel={() => setRejecting(null)}
          onSubmit={reject}
          noGuard
        />
      </Dialog>
    </Stack>
  );
}
