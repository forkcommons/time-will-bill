import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DataTable,
  DateText,
  Dialog,
  Form,
  Grid,
  LinkButton,
  Money,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  useCan,
  useLive,
  useMe,
  useToast,
  type BulkAction,
  type Filter,
  type Page,
  type Values,
} from "../../kit";
import { approverPermission, expensesApi, StatusBadge, statuses, useChoices } from "./parts.tsx";
import type { Expense } from "./types/index.ts";

interface ExpensePage extends Page<Expense> {
  total_amount: number | null;
}

export default function ExpenseList() {
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const can = useCan();
  const canApprove = can({ permission: approverPermission });
  const canMileage = can({ module: "mileage" });
  const choices = useChoices();
  const ocr = useQuery({
    queryKey: ["expenses", "ocr"],
    queryFn: () => api.get<{ available: boolean }>(`${expensesApi}/ocr-status`),
  });
  const canScan = ocr.data?.available === true;
  const [totals, setTotals] = useState<{ count: number; amount: number | null } | null>(null);
  const [rejecting, setRejecting] = useState<(string | number)[] | null>(null);
  const reject = async (values: Values) => {
    const reply = await api.post<{ message: string }>(`${expensesApi}/bulk-status`, {
      expense_ids: rejecting,
      status: "rejected",
      rejection_reason: String(values.rejection_reason ?? ""),
    });
    setRejecting(null);
    await client.invalidateQueries({ queryKey: ["expenses"] });
    if (reply.message) toast(reply.message);
  };
  useLive("expense.", () => void client.invalidateQueries({ queryKey: ["expenses"] }));

  const filters: Filter[] = [
    { name: "status", label: t("Status"), options: statuses() },
    {
      name: "category",
      label: t("Category"),
      options: (choices.data?.categories ?? []).map((value) => ({ value, label: value })),
    },
    {
      name: "project_id",
      label: t("Project"),
      options: (choices.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "client_id",
      label: t("Client"),
      options: (choices.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
    },
    ...(me.user.is_admin && choices.data?.users?.length
      ? [
          {
            name: "user_id",
            label: t("User"),
            options: choices.data.users.map((u) => ({ value: String(u.id), label: u.username })),
          },
        ]
      : []),
    {
      name: "billable",
      label: t("Billable"),
      options: [
        { value: "true", label: t("Yes") },
        { value: "false", label: t("No") },
      ],
    },
    {
      name: "reimbursable",
      label: t("Reimbursable"),
      options: [
        { value: "true", label: t("Yes") },
        { value: "false", label: t("No") },
      ],
    },
    { name: "start_date", label: t("Start Date"), type: "date" },
    { name: "end_date", label: t("End Date"), type: "date" },
  ];

  const actions: BulkAction[] | undefined = me.user.is_admin
    ? [
        {
          label: t("Approve selected"),
          run: async (ids) => {
            const reply = await api.post<{ approved: number; message: string }>(`${expensesApi}/bulk-approve`, {
              expense_ids: ids,
            });
            toast(reply.message);
          },
        },
        {
          label: t("Mark pending"),
          run: async (ids) => {
            const reply = await api.post<{ message: string }>(`${expensesApi}/bulk-status`, {
              expense_ids: ids,
              status: "pending",
            });
            if (reply.message) toast(reply.message);
          },
        },
        {
          label: t("Mark approved"),
          run: async (ids) => {
            const reply = await api.post<{ message: string }>(`${expensesApi}/bulk-status`, {
              expense_ids: ids,
              status: "approved",
            });
            if (reply.message) toast(reply.message);
          },
        },
        {
          label: t("Mark rejected"),
          run: async (ids) => setRejecting(ids),
        },
        {
          label: t("Mark reimbursed"),
          run: async (ids) => {
            const reply = await api.post<{ message: string }>(`${expensesApi}/bulk-status`, {
              expense_ids: ids,
              status: "reimbursed",
            });
            if (reply.message) toast(reply.message);
          },
        },
        {
          label: t("Delete selected"),
          confirm: t("The selected expenses and their receipts are deleted. This cannot be undone."),
          run: async (ids) => {
            const reply = await api.post<{ deleted_count: number; skipped_count: number; message: string }>(
              `${expensesApi}/bulk-delete`,
              { expense_ids: ids },
            );
            if (reply.message) toast(reply.message);
          },
        },
      ]
    : undefined;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Expenses")}
        sub={t("Track and manage business expenses")}
        actions={
          <>
            <LinkButton to="/expenses/dashboard">{t("Dashboard")}</LinkButton>
            {canScan ? (
              <LinkButton to="/expenses/scan">{t("Scan Receipt")}</LinkButton>
            ) : (
              <Button disabled title={t("This computer does not have the helper that reads receipt pictures.")}>{t("Scan Receipt")}</Button>
            )}
            {canApprove && <LinkButton to="/expenses/approvals">{t("Approvals")}</LinkButton>}
            {canMileage && <LinkButton to="/mileage/new">{t("New Mileage")}</LinkButton>}
            <LinkButton to="/expenses/new" variant="primary">
              {t("New Expense")}
            </LinkButton>
          </>
        }
      />
      {ocr.data && !ocr.data.available && (
        <Card title={t("Receipt reading is not available")}>
          <p>{t("This computer does not have the helper that reads receipt pictures, so the Scan Receipt button is off. Add the expense by hand.")}</p>
        </Card>
      )}
      <Grid min={12}>
        <StatTile label={t("Total Expenses")} value={totals ? <Num value={totals.count} /> : <span className="muted">—</span>} />
        <StatTile
          label={t("Total Amount")}
          value={<Money value={totals?.amount ?? null} />}
        />
      </Grid>
      <DataTable<Expense>
        id="expenses"
        load={async (params) => {
          const page = await api.get<ExpensePage>(expensesApi, params);
          setTotals({ count: page.total, amount: page.total_amount });
          return page;
        }}
        filters={filters}
        rowLink={(e) => `/expenses/${e.id}`}
        exports={[{ label: t("Export to CSV"), path: `${expensesApi}/export` }]}
        actions={actions}
        columns={[
          {
            id: "expense_date",
            label: t("Date"),
            sort: true,
            render: (e) => <DateText value={e.expense_date} />,
          },
          {
            id: "title",
            label: t("Title"),
            sort: true,
            render: (e) => (
              <>
                <div>
                  <Data>{e.title}</Data>
                </div>
                {e.vendor && (
                  <div className="muted">
                    <Data>{e.vendor}</Data>
                  </div>
                )}
              </>
            ),
          },
          {
            id: "category",
            label: t("Category"),
            sort: true,
            render: (e) => <Data>{e.category}</Data>,
          },
          {
            id: "amount",
            label: t("Amount"),
            sort: true,
            end: true,
            render: (e) => (
              <>
                <Money value={e.total_amount} currency={e.currency_code} />{" "}
                {e.billable && <Badge tone="good">{t("Billable")}</Badge>}
              </>
            ),
          },
          {
            id: "status",
            label: t("Status"),
            sort: true,
            render: (e) => <StatusBadge status={e.status} />,
          },
          { id: "user", label: t("User"), render: (e) => (e.user ? <Data>{e.user}</Data> : <span className="muted">—</span>) },
          {
            id: "project",
            label: t("Project"),
            render: (e) => (e.project ? <Data>{e.project}</Data> : <span className="muted">—</span>),
          },
          {
            id: "view",
            label: t("Actions"),
            render: (e) => (
              <span style={{ whiteSpace: "nowrap" }}>
                <LinkButton to={`/expenses/${e.id}`} small>
                  {t("View")}
                </LinkButton>
              </span>
            ),
          },
        ]}
        empty={{
          title: t("No expenses yet"),
          text: t("Track your business expenses to keep accurate records. Create your first expense to start."),
          action: (
            <LinkButton to="/expenses/new" variant="primary">
              {t("Create Your First Expense")}
            </LinkButton>
          ),
        }}
      />
      <Dialog open={rejecting !== null} title={t("Reject Expenses")} onClose={() => setRejecting(null)}>
        <Form
          fields={[
            {
              name: "rejection_reason",
              label: t("Reason"),
              type: "textarea",
              required: true,
              placeholder: t("Explain why these expenses are rejected"),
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
