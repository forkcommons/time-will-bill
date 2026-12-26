import { useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  ErrorBox,
  Facts,
  Form,
  Grid,
  LinkButton,
  Loading,
  Money,
  PageHead,
  Stack,
  StatTile,
  t,
  useCan,
  useLive,
  useMe,
  useToast,
  type Values,
} from "../../kit";
import { approverPermission, expensesApi, StatusBadge, statusTone, useExpense } from "./parts.tsx";

export default function ExpenseDetail() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const can = useCan();
  const query = useExpense(id);
  const [rejecting, setRejecting] = useState(false);
  const [askingDelete, setAskingDelete] = useState(false);
  useLive("expense.", () => void query.refetch());

  if (!query.data) {
    return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  }
  const e = query.data.expense;
  const owner = e.user_id === me.user.id;
  const isAdmin = me.user.is_admin;
  const canApprove = can({ permission: approverPermission });
  const canEdit = isAdmin || (owner && e.status !== "approved" && e.status !== "reimbursed");
  const canDelete = isAdmin || (owner && e.status === "pending");
  const refresh = async () => client.invalidateQueries({ queryKey: ["expenses"] });

  const approve = async () => {
    await api.post(`${expensesApi}/${e.id}/approve`, {});
    toast(t("Expense approved successfully"));
    await refresh();
  };
  const reject = async (values: Values) => {
    await api.post(`${expensesApi}/${e.id}/reject`, { rejection_reason: values.rejection_reason });
    toast(t("Expense rejected"));
    setRejecting(false);
    await refresh();
  };
  const reimburse = async () => {
    await api.post(`${expensesApi}/${e.id}/reimburse`, {});
    toast(t("Expense marked as reimbursed"));
    await refresh();
  };
  const remove = async () => {
    await api.post(`${expensesApi}/${e.id}/delete`, {});
    toast(t("Expense deleted successfully"));
    await navigate("/expenses");
    await client.invalidateQueries({
      queryKey: ["expenses"],
      predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(e.id)),
    });
    client.removeQueries({ queryKey: ["expenses", "one", String(e.id)] });
  };

  const info: [string, ReactNode][] = [
    [t("Date"), <DateText value={e.expense_date} />],
    [t("Category"), <Data>{e.category}</Data>],
    [t("Title"), <Data>{e.title}</Data>],
    [t("Amount"), <Money value={e.amount} currency={e.currency_code} />],
    ...(e.quantity !== null ? [[t("Quantity"), <span><Data>{e.quantity}</Data> {e.unit ? <Data>{e.unit}</Data> : null}</span>] as [string, ReactNode]] : []),
    ...(e.unit_price !== null ? [[t("Price for one unit"), <Money value={e.unit_price} currency={e.currency_code} />] as [string, ReactNode]] : []),
    [t("Tax Amount"), <Money value={e.tax_amount} currency={e.currency_code} />],
    [t("Total (with tax)"), <Money value={e.total_amount} currency={e.currency_code} />],
  ];
  if (e.description) {
    info.push([
      t("Description"),
      <span data-raw="" style={{ whiteSpace: "pre-wrap" }}>
        {e.description}
      </span>,
    ]);
  }

  const payment: [string, ReactNode][] = [];
  if (e.vendor) payment.push([t("Vendor"), <Data>{e.vendor}</Data>]);
  if (e.payment_method) payment.push([t("Payment Method"), <Data>{e.payment_method}</Data>]);
  if (e.payment_date) payment.push([t("Payment Date"), <DateText value={e.payment_date} />]);
  if (e.receipt_number) payment.push([t("Receipt/Invoice Number"), <Data>{e.receipt_number}</Data>]);

  const status: [string, ReactNode][] = [
    [t("Approval Status"), <StatusBadge status={e.status} />],
    [t("Billable"), <Badge tone={e.billable ? "good" : "neutral"}>{e.billable ? t("Yes") : t("No")}</Badge>],
    [t("Reimbursable"), <Badge tone={e.reimbursable ? "good" : "neutral"}>{e.reimbursable ? t("Yes") : t("No")}</Badge>],
  ];
  if (e.invoiced) status.push([t("Invoiced"), <Badge tone="good">{t("Yes")}</Badge>]);

  const associated: [string, ReactNode][] = [
    [t("User"), e.user ? <Data>{e.user}</Data> : <span className="muted">—</span>],
  ];
  if (e.project) associated.push([t("Project"), <Data>{e.project}</Data>]);
  if (e.client) associated.push([t("Client"), <Data>{e.client}</Data>]);
  if (e.approver) associated.push([t("Approved By"), <Data>{e.approver}</Data>]);
  if (e.approved_at) associated.push([t("Approved At"), <DateText value={e.approved_at} />]);

  return (
    <Stack gap="large">
      <PageHead
        title={t("Expense Details")}
        back={{ to: "/expenses", label: t("Expenses") }}
        actions={
          canEdit ? (
            <LinkButton to={`/expenses/${e.id}/edit`} variant="primary">
              {t("Edit")}
            </LinkButton>
          ) : undefined
        }
      />
      <Grid min={11}>
        <StatTile label={t("Amount")} value={<Money value={e.amount} currency={e.currency_code} />} />
        <StatTile
          label={t("Total (with tax)")}
          value={<Money value={e.total_amount} currency={e.currency_code} />}
        />
        <StatTile tone={statusTone[e.status]} label={t("Status")} value={<StatusBadge status={e.status} />} />
      </Grid>

      {e.status === "pending" && canApprove && (
        <Card title={t("Pending Approval")}>
          <Stack>
            <p>{t("This expense needs review. Approve it, or reject it with a reason.")}</p>
            <div className="row">
              <Button variant="primary" onClick={() => void approve()}>
                {t("Approve")}
              </Button>
              <Button variant="danger" onClick={() => setRejecting(true)}>
                {t("Reject")}
              </Button>
            </div>
          </Stack>
        </Card>
      )}
      {e.status === "approved" && isAdmin && e.reimbursable && !e.reimbursed && (
        <Card title={t("Reimbursement Pending")}>
          <Stack>
            <p>{t("The expense is approved and waits to be paid back.")}</p>
            <div className="row">
              <Button onClick={() => void reimburse()}>{t("Mark as Reimbursed")}</Button>
            </div>
          </Stack>
        </Card>
      )}

      <Grid min={20}>
        <Stack gap="large">
          <Card title={t("Expense Information")}>
            <Facts items={info} />
          </Card>
          {payment.length > 0 && (
            <Card title={t("Payment Details")}>
              <Facts items={payment} />
            </Card>
          )}
          {e.receipt_path && (
            <Card title={t("Receipt")}>
              <div className="row">
                <a
                  className="btn quiet"
                  href={`${expensesApi}/${e.id}/receipt`}
                  target="_blank"
                  rel="noreferrer"
                >
                  {t("View Receipt")}
                </a>
              </div>
            </Card>
          )}
          {e.notes && (
            <Card title={t("Notes")}>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>
                {e.notes}
              </p>
            </Card>
          )}
          {e.rejection_reason && (
            <Card title={t("Rejection Reason")}>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>
                {e.rejection_reason}
              </p>
            </Card>
          )}
        </Stack>

        <Stack gap="large">
          <Card title={t("Status")}>
            <Facts items={status} />
          </Card>
          <Card title={t("Associated With")}>
            <Facts items={associated} />
          </Card>
          {e.tags.length > 0 && (
            <Card title={t("Tags")}>
              <div className="row">
                {e.tags.map((tag) => (
                  <span key={tag} className="chip" data-raw="">
                    {tag}
                  </span>
                ))}
              </div>
            </Card>
          )}
          <Card title={t("Metadata")}>
            <Facts
              items={[
                [t("Created"), <DateText value={e.created_at} />],
                [t("Updated"), <DateText value={e.updated_at} />],
              ]}
            />
          </Card>
          {(canEdit || canDelete) && (
            <Card title={t("Actions")}>
              <Stack>
                {canEdit && <LinkButton to={`/expenses/${e.id}/edit`}>{t("Edit Expense")}</LinkButton>}
                {canDelete && (
                  <Button variant="danger" onClick={() => setAskingDelete(true)}>
                    {t("Delete Expense")}
                  </Button>
                )}
              </Stack>
            </Card>
          )}
        </Stack>
      </Grid>

      <Dialog open={rejecting} title={t("Reject Expense")} onClose={() => setRejecting(false)}>
        <Form
          fields={[
            {
              name: "rejection_reason",
              label: t("Reason for rejection"),
              type: "textarea",
              required: true,
              placeholder: t("Explain why this expense is rejected"),
            },
          ]}
          submitLabel={t("Reject")}
          onCancel={() => setRejecting(false)}
          onSubmit={reject}
          noGuard
        />
      </Dialog>
      <ConfirmDelete
        open={askingDelete}
        title={t("Delete Expense")}
        lost={t("The expense and its receipt are deleted. This cannot be undone.")}
        label={t("Delete")}
        onClose={() => setAskingDelete(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
