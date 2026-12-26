import { useState } from "react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams, useSearchParams } from "react-router";
import { api, Badge, Button, Card, ConfirmDelete, DataTable, DateText, Dialog, Form, Grid, Loading, Money, Num, PageHead, Row, Stack, StatTile, t, useCan, useMe, useSettings, useToast, type Field, type Values } from "../../kit";
import { codes, id as toId } from "./parts.tsx";
import type { CategoryChoice, CostList, ProjectCost, RecurringCost } from "./types/index.ts";

function RecurringDialog({ projectId, item, categories, onClose }: { projectId: string; item?: RecurringCost; categories: CategoryChoice[]; onClose: () => void }) {
  const client = useQueryClient();
  const settings = useSettings();
  const toast = useToast();
  const fields = [
    { name: "description", label: t("Description"), type: "text" as const, required: true, maxLength: 500 },
    {
      name: "category_id",
      label: t("Category"),
      type: "choice" as const,
      required: true,
      options: categories.map((c) => ({ value: String(c.id), label: c.name })),
    },
    { name: "amount", label: t("Amount"), type: "money" as const, required: true },
    {
      name: "frequency",
      label: t("Frequency"),
      type: "choice" as const,
      required: true,
      options: [
        { value: "daily", label: t("Daily") },
        { value: "weekly", label: t("Weekly") },
        { value: "monthly", label: t("Monthly") },
        { value: "yearly", label: t("Yearly") },
      ],
    },
    { name: "interval", label: t("Every"), type: "number" as const, presets: ["1", "2", "3"].map((v) => ({ label: v, value: v })) },
    { name: "next_run_date", label: t("Next Run Date"), type: "date" as const, required: true },
    { name: "end_date", label: t("End Date"), type: "date" as const },
    { name: "billable", label: t("Billable"), type: "switch" as const },
    { name: "is_active", label: t("Active"), type: "switch" as const },
    { name: "currency_code", label: t("Currency"), type: "text" as const, maxLength: 3 },
  ];
  return (
    <Dialog open title={item ? t("Edit Recurring Cost") : t("Add Recurring Cost")} onClose={onClose} wide>
      <Form
        fields={fields}
        values={
          item
            ? {
                description: item.description,
                category_id: item.category_id === null ? "" : String(item.category_id),
                amount: item.amount,
                frequency: item.frequency,
                interval: item.interval,
                next_run_date: item.next_run_date,
                end_date: item.end_date ?? "",
                billable: item.billable,
                is_active: item.is_active,
                currency_code: item.currency_code,
              }
            : {
                amount: undefined,
                frequency: "monthly",
                interval: 1,
                next_run_date: new Date().toISOString().slice(0, 10),
                billable: true,
                is_active: true,
                currency_code: settings.currency ?? "EUR",
              }
        }
        submitLabel={item ? t("Save Changes") : t("Add Recurring Cost")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values: Values) => {
          const body = {
            ...values,
            category_id: Number(values.category_id),
            interval: Number(values.interval ?? 1),
          };
          if (item) await api.patch(`/api/v1/recurring-costs/${item.id}`, body);
          else await api.post(`/api/v1/projects/${projectId}/recurring-costs`, body);
          await client.invalidateQueries({ queryKey: ["prices-recurring", projectId] });
          toast(item ? t("Recurring cost updated successfully") : t("Recurring cost created successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function ProjectCosts() {
  const { id: projectId = "" } = useParams();
  const can = useCan();
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState<ProjectCost | "new" | null>(null);
  const [deleting, setDeleting] = useState<ProjectCost | null>(null);
  const [recurringDialog, setRecurringDialog] = useState<{ item?: RecurringCost } | null>(null);
  const [deleteRecurring, setDeleteRecurring] = useState<RecurringCost | null>(null);
  const [money, setMoney] = useState(false);
  const url = `/api/v1/projects/${projectId}/costs`;
  // The sums and choices come with every page of the list; they count what the filters of the table let through.
  const [address] = useSearchParams();
  const filtered = Object.fromEntries(["start_date", "end_date", "category_id"].map((name) => [name, address.get(name) ?? ""]).filter(([, value]) => value));
  const summary = useQuery({ queryKey: ["prices-costs-sum", projectId, filtered], queryFn: () => api.get<CostList>(url, filtered), placeholderData: keepPreviousData }).data;
  const recurring = useQuery({
    queryKey: ["prices-recurring", projectId],
    queryFn: () => api.get<{ recurring_costs: RecurringCost[] }>(`/api/v1/projects/${projectId}/recurring-costs`),
  });
  const table = `project-costs-${projectId}`;
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: [table] });
    await client.invalidateQueries({ queryKey: ["prices-costs-sum", projectId] });
    await client.invalidateQueries({ queryKey: ["prices-recurring", projectId] });
  };
  const canChange = (userId: number) => me.user.is_admin || me.user.id === userId;
  const removeRecurring = async () => {
    if (!deleteRecurring) return;
    await api.del(`/api/v1/recurring-costs/${deleteRecurring.id}`);
    toast(t("Recurring cost deleted successfully"));
    setDeleteRecurring(null);
    await refresh();
  };
  const generateNow = async (item: RecurringCost) => {
    await api.post(`/api/v1/projects/${projectId}/recurring-costs/${item.id}/generate-now`, {});
    toast(t("Cost generated"));
    await refresh();
  };

  const fields = (cost: ProjectCost | null): Field[] => [
    { name: "description", label: t("Description"), type: "text", required: true, maxLength: 500 },
    {
      name: "category_id", label: t("Category"), type: "choice", required: cost === null || cost.category_id !== null,
      // An old category stays choosable on the record that has it.
      options: (summary?.categories ?? []).filter((c) => c.is_active || c.id === cost?.category_id).map((c) => ({ value: c.id, label: c.name })),
    },
    // Someone who may not see amounts leaves this empty to keep it.
    { name: "amount", label: t("Amount"), type: "money", required: cost === null || cost.amount !== null, currency: cost?.currency_code ?? summary?.currency_code },
    { name: "cost_date", label: t("Date"), type: "date", required: true },
    { name: "currency_code", label: t("Currency"), type: "choice", required: true, options: codes(summary?.currencies ?? []) },
    { name: "billable", label: t("Billable"), type: "switch" },
    { name: "notes", label: t("Notes"), type: "textarea" },
  ];
  const save = async (values: Values) => {
    const body = { ...values, category_id: toId(values.category_id) ?? undefined, amount: values.amount ?? undefined, notes: values.notes ?? "" };
    if (editing === "new") await api.post(url, body);
    else await api.put(`/api/v1/project-costs/${editing!.id}`, body);
    setEditing(null);
    await refresh();
    toast(editing === "new" ? t("Cost added") : t("Cost updated"));
  };

  const today = new Date().toISOString().slice(0, 10);
  return (
    <Stack gap="large">
      <PageHead
        title={t("Project costs")}
        sub={summary && <span data-raw="">{summary.project_name}</span>}
        back={{ to: `/projects/${projectId}`, label: t("Project") }}
        actions={
          <>
            {can("edit_projects") && <Button onClick={() => setMoney(true)}>{t("Currency")}</Button>}
            <Button variant="primary" onClick={() => setEditing("new")}>{t("Add Cost")}</Button>
          </>
        }
      />
      {summary && (
        <Grid min={10}>
          <StatTile label={t("Total costs")} value={<Money value={summary.total_costs} currency={summary.currency_code} />} />
          <StatTile tone="info" label={t("Billable costs")} value={<Money value={summary.billable_costs} currency={summary.currency_code} />} />
          <StatTile label={t("Entries")} value={<Num value={summary.count} />} />
        </Grid>
      )}
      <Card>
        <DataTable<ProjectCost>
          id={table}
          search={false}
          load={async (params) => {
            const reply = await api.get<CostList>(url, params);
            return { items: reply.costs, total: reply.count, page: reply.pagination.page, per_page: reply.pagination.per_page };
          }}
          filters={[
            { name: "start_date", label: t("From"), type: "date" },
            { name: "end_date", label: t("Until"), type: "date" },
            { name: "category_id", label: t("Category"), options: (summary?.categories ?? []).map((c) => ({ value: String(c.id), label: c.name })) },
          ]}
          columns={[
            { id: "cost_date", label: t("Date"), render: (c) => <DateText value={c.cost_date} /> },
            { id: "description", label: t("Description"), render: (c) => <span data-raw="">{c.description}</span> },
            { id: "category", label: t("Category"), render: (c) => <span data-raw="">{c.category_name}</span> },
            { id: "user", label: t("Person"), render: (c) => <span data-raw="">{c.user}</span> },
            { id: "amount", label: t("Amount"), end: true, render: (c) => <Money value={c.amount} currency={c.currency_code} /> },
            { id: "state", label: t("Status"), render: (c) => (c.invoiced ? <Badge tone="good">{t("Billed")}</Badge> : c.billable ? <Badge tone="info">{t("Billable")}</Badge> : <Badge>{t("Not billable")}</Badge>) },
            { id: "actions", label: t("Actions"), end: true, render: (c) => (
              <span className="row">
                <Button small onClick={() => setEditing(c)}>{t("Edit")}</Button>
                <Button small variant="danger" disabled={c.invoiced} onClick={() => setDeleting(c)}>{t("Delete")}</Button>
              </span>
            ) },
          ]}
          empty={{ title: t("No costs yet"), text: t("Log travel, materials and other costs of this project."), action: <Button variant="primary" onClick={() => setEditing("new")}>{t("Add Your First Cost")}</Button> }}
        />
      </Card>
      {!!summary?.category_breakdown.length && (
        <Card title={t("Costs by category")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr><th>{t("Category")}</th><th className="end">{t("Entries")}</th><th className="end">{t("Amount")}</th></tr>
              </thead>
              <tbody>
                {summary.category_breakdown.map((c) => (
                  <tr key={`${c.category_id} ${c.category}`}>
                    <td data-raw="" data-label={t("Category")}>{c.category}</td>
                    <td className="end" data-label={t("Entries")}><Num value={c.count} /></td>
                    <td className="end" data-label={t("Amount")}><Money value={c.total_amount} currency={summary.currency_code} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
      <Card title={t("Recurring costs")} actions={<Button onClick={() => setRecurringDialog({})}>{t("Add Recurring Cost")}</Button>}>
        {recurring.isPending && <Loading />}
        {recurring.data && !recurring.data.recurring_costs.length && (
          <p className="muted">{t("No recurring costs yet")}</p>
        )}
        {recurring.data && recurring.data.recurring_costs.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Description")}</th>
                  <th scope="col">{t("Category")}</th>
                  <th scope="col" className="end">{t("Amount")}</th>
                  <th scope="col">{t("Frequency")}</th>
                  <th scope="col">{t("Next Run Date")}</th>
                  <th scope="col">{t("Active")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {recurring.data.recurring_costs.map((item) => (
                  <tr key={item.id}>
                    <td data-label={t("Description")} data-raw="">{item.description}</td>
                    <td data-label={t("Category")} data-raw="">{item.category_name}</td>
                    <td data-label={t("Amount")} className="end"><Money value={item.amount} currency={item.currency_code} /></td>
                    <td data-label={t("Frequency")}><span data-raw="">{item.frequency}</span> · <span data-fmt="">{item.interval}</span></td>
                    <td data-label={t("Next Run Date")}><DateText value={item.next_run_date} /></td>
                    <td data-label={t("Active")}>{item.is_active ? t("Yes") : t("No")}</td>
                    <td data-label={t("Actions")}>
                      {canChange(item.user_id) && (
                        <Row>
                          <Button small onClick={() => void generateNow(item)}>{t("Generate now")}</Button>
                          <Button small onClick={() => setRecurringDialog({ item })}>{t("Edit")}</Button>
                          <Button small variant="danger" onClick={() => setDeleteRecurring(item)} aria-label={t("Delete Recurring Cost")}>{t("Delete")}</Button>
                        </Row>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <Dialog title={editing === "new" ? t("Add Cost") : t("Edit Cost")} open={editing !== null} onClose={() => setEditing(null)}>
        {editing !== null && summary && (
          <Form
            noGuard
            fields={fields(editing === "new" ? null : editing)}
            values={editing === "new" ? { billable: true, cost_date: today, currency_code: summary.currency_code } : { ...editing }}
            submitLabel={editing === "new" ? t("Add Cost") : t("Update Cost")}
            onCancel={() => setEditing(null)}
            onSubmit={save}
          />
        )}
      </Dialog>
      <Dialog title={t("Currency of this project")} open={money} onClose={() => setMoney(false)}>
        {money && summary && (
          <Form
            noGuard
            fields={[{ name: "currency_code", label: t("Currency"), type: "choice", options: codes(summary.currencies), help: t("Leave empty to use the currency of the client or the office") }]}
            onCancel={() => setMoney(false)}
            onSubmit={async (values) => {
              await api.put(`/api/v1/projects/${projectId}/price-currency`, values);
              setMoney(false);
              await refresh();
              toast(t("Currency saved"));
            }}
          />
        )}
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete cost")}
        lost={t("This cost is deleted and no longer counts for the project.")}
        onClose={() => setDeleting(null)}
        onDelete={async () => {
          await api.del(`/api/v1/project-costs/${deleting!.id}`);
          setDeleting(null);
          await refresh();
          toast(t("Cost deleted"));
        }}
      />
      {recurringDialog && summary && (
        <RecurringDialog
          projectId={projectId}
          item={recurringDialog.item}
          categories={(summary.categories ?? []).filter((c) => c.is_active || c.id === recurringDialog.item?.category_id)}
          onClose={() => setRecurringDialog(null)}
        />
      )}
      <ConfirmDelete
        open={deleteRecurring !== null}
        title={t("Delete Recurring Cost")}
        lost={t("This recurring cost is removed. Costs already made stay.")}
        onClose={() => setDeleteRecurring(null)}
        onDelete={removeRecurring}
      />
    </Stack>
  );
}
