import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, Data, DateText, Dialog, EmptyState, ErrorBox, Form, LinkButton, Loading, Money,
  PageHead, Row, Stack, t, useMe, useSettings, useToast, type Values,
} from "../../kit";
import { useProject } from "./parts.tsx";
import type { Cost, ExpenseCategoryOption, RecurringCost } from "./types/index.ts";

function CostDialog({ projectId, cost, categories, onClose }: { projectId: number; cost?: Cost; categories: ExpenseCategoryOption[]; onClose: () => void }) {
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
    { name: "cost_date", label: t("Date"), type: "date" as const, required: true },
    { name: "billable", label: t("Billable"), type: "switch" as const },
    { name: "currency_code", label: t("Currency"), type: "text" as const, maxLength: 3 },
    { name: "notes", label: t("Notes"), type: "textarea" as const },
  ];
  return (
    <Dialog open title={cost ? t("Edit Cost") : t("Add Cost")} onClose={onClose}>
      <Form
        fields={fields}
        values={
          cost
            ? {
                description: cost.description,
                category_id: cost.category_id === null ? "" : String(cost.category_id),
                amount: cost.amount,
                cost_date: cost.cost_date,
                billable: cost.billable,
                currency_code: cost.currency_code,
                notes: cost.notes ?? "",
              }
            : { billable: true, cost_date: new Date().toISOString().slice(0, 10), currency_code: settings.currency ?? "EUR" }
        }
        submitLabel={cost ? t("Save Changes") : t("Add Cost")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          const body = { ...values, category_id: Number(values.category_id) };
          if (cost) await api.patch(`/api/v1/project-costs/${cost.id}`, body);
          else await api.post(`/api/v1/projects/${projectId}/costs`, body);
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(cost ? t("Cost updated successfully") : t("Cost added successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

function RecurringDialog({ projectId, item, categories, onClose }: { projectId: number; item?: RecurringCost; categories: ExpenseCategoryOption[]; onClose: () => void }) {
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
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(item ? t("Recurring cost updated successfully") : t("Recurring cost created successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function ProjectCosts() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const detail = useProject();
  const [costDialog, setCostDialog] = useState<{ cost?: Cost } | null>(null);
  const [recurringDialog, setRecurringDialog] = useState<{ item?: RecurringCost } | null>(null);
  const [deleteCost, setDeleteCost] = useState<Cost | null>(null);
  const [deleteRecurring, setDeleteRecurring] = useState<RecurringCost | null>(null);
  const costs = useQuery({
    queryKey: ["projects", "costs", id],
    queryFn: () => api.get<{ costs: Cost[]; total_costs: number; billable_costs: number; count: number }>(`/api/v1/projects/${id}/costs`),
  });
  const recurring = useQuery({
    queryKey: ["projects", "recurring", id],
    queryFn: () => api.get<{ recurring_costs: RecurringCost[] }>(`/api/v1/projects/${id}/recurring-costs`),
  });
  const categories = useQuery({
    queryKey: ["projects", "expense-categories"],
    queryFn: () => api.get<{ expense_categories: ExpenseCategoryOption[] }>("/api/v1/projects/expense-categories"),
  });
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;
  const cats = categories.data?.expense_categories ?? [];
  const canChange = (userId: number) => me.user.is_admin || me.user.id === userId;

  const removeCost = async () => {
    if (!deleteCost) return;
    await api.del(`/api/v1/project-costs/${deleteCost.id}`);
    toast(t("Cost deleted successfully"));
    setDeleteCost(null);
    await client.invalidateQueries({ queryKey: ["projects"] });
  };
  const removeRecurring = async () => {
    if (!deleteRecurring) return;
    await api.del(`/api/v1/recurring-costs/${deleteRecurring.id}`);
    toast(t("Recurring cost deleted successfully"));
    setDeleteRecurring(null);
    await client.invalidateQueries({ queryKey: ["projects"] });
  };
  const generateNow = async (item: RecurringCost) => {
    await api.post(`/api/v1/projects/${id}/recurring-costs/${item.id}/generate-now`, {});
    toast(t("Cost generated"));
    await client.invalidateQueries({ queryKey: ["projects"] });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Costs")}
        sub={<span data-raw="">{project.name}</span>}
        back={{ to: `/projects/${id}`, label: t("Project") }}
        actions={
          <>
            <LinkButton to={`/projects/${id}`} small>{t("Project")}</LinkButton>
            <Button variant="primary" onClick={() => setCostDialog({})}>{t("Add Cost")}</Button>
          </>
        }
      />
      <ErrorBox error={costs.error ?? recurring.error} />
      <Card title={t("Project Costs")}>
        {costs.isPending && <Loading />}
        {costs.data && (
          <>
            <Row between>
              <span>{t("Total")}: <Money value={costs.data.total_costs} /></span>
              <span>{t("Billable")}: <Money value={costs.data.billable_costs} /></span>
            </Row>
            {!costs.data.costs.length ? (
              <EmptyState title={t("No costs yet")} text={t("Add the costs of this project to see them here.")} />
            ) : (
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Description")}</th>
                    <th scope="col">{t("Date")}</th>
                    <th scope="col">{t("Category")}</th>
                    <th scope="col" className="end">{t("Amount")}</th>
                    <th scope="col">{t("Billable")}</th>
                    <th scope="col">{t("State")}</th>
                    <th scope="col">{t("Change")}</th>
                  </tr>
                </thead>
                <tbody>
                  {costs.data.costs.map((cost) => (
                    <tr key={cost.id}>
                      <td data-label={t("Description")} data-raw="">{cost.description}</td>
                      <td data-label={t("Date")}><DateText value={cost.cost_date} /></td>
                      <td data-label={t("Category")} data-raw="">{cost.category_name}</td>
                      <td data-label={t("Amount")} className="end"><Money value={cost.amount} /></td>
                      <td data-label={t("Billable")}>{cost.billable ? t("Yes") : t("No")}</td>
                      <td data-label={t("State")}>{cost.invoiced ? t("Invoiced") : t("Not invoiced")}</td>
                      <td data-label={t("Change")}>
                        {canChange(cost.user_id) && (
                          <Row>
                            <Button small onClick={() => setCostDialog({ cost })}>{t("Edit")}</Button>
                            <Button small variant="danger" onClick={() => setDeleteCost(cost)}>{t("Delete")}</Button>
                          </Row>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </>
        )}
      </Card>
      <Card title={t("Recurring Costs")} actions={<Button onClick={() => setRecurringDialog({})}>{t("Add Recurring Cost")}</Button>}>
        {recurring.isPending && <Loading />}
        {recurring.data && !recurring.data.recurring_costs.length && (
          <EmptyState title={t("No recurring costs yet")} text={t("Add a cost that repeats each month or week.")} />
        )}
        {recurring.data && recurring.data.recurring_costs.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Description")}</th>
                <th scope="col">{t("Category")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
                <th scope="col">{t("Frequency")}</th>
                <th scope="col">{t("Next Run Date")}</th>
                <th scope="col">{t("Active")}</th>
                <th scope="col">{t("Change")}</th>
              </tr>
            </thead>
            <tbody>
              {recurring.data.recurring_costs.map((item) => (
                <tr key={item.id}>
                  <td data-label={t("Description")} data-raw="">{item.description}</td>
                  <td data-label={t("Category")} data-raw="">{item.category_name}</td>
                  <td data-label={t("Amount")} className="end"><Money value={item.amount} /></td>
                  <td data-label={t("Frequency")}><Data>{item.frequency}</Data> · <span data-fmt="">{item.interval}</span></td>
                  <td data-label={t("Next Run Date")}><DateText value={item.next_run_date} /></td>
                  <td data-label={t("Active")}>{item.is_active ? t("Yes") : t("No")}</td>
                  <td data-label={t("Change")}>
                    {canChange(item.user_id) && (
                      <Row>
                        <Button small onClick={() => void generateNow(item)}>{t("Generate now")}</Button>
                        <Button small onClick={() => setRecurringDialog({ item })}>{t("Edit")}</Button>
                        <Button small variant="danger" onClick={() => setDeleteRecurring(item)}>{t("Delete")}</Button>
                      </Row>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      {costDialog && <CostDialog projectId={project.id} cost={costDialog.cost} categories={cats} onClose={() => setCostDialog(null)} />}
      {recurringDialog && <RecurringDialog projectId={project.id} item={recurringDialog.item} categories={cats} onClose={() => setRecurringDialog(null)} />}
      <ConfirmDelete open={deleteCost !== null} title={t("Delete Cost")} lost={t("This cost is removed from the project.")} onClose={() => setDeleteCost(null)} onDelete={removeCost} />
      <ConfirmDelete open={deleteRecurring !== null} title={t("Delete Recurring Cost")} lost={t("This recurring cost is removed. Costs already made stay.")} onClose={() => setDeleteRecurring(null)} onDelete={removeRecurring} />
    </Stack>
  );
}
