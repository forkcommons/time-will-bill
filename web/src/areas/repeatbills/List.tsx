import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, ConfirmDelete, DataTable, DateText, LinkButton, PageHead, Stack, t, useLive, useToast, type Page } from "../../kit";
import { API, scheduleText, StatusBadge } from "./parts.tsx";
import type { RecurringInvoice } from "./types/index.ts";

export default function RecurringInvoiceList() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const [deleting, setDeleting] = useState<RecurringInvoice | null>(null);
  useLive("recurring_invoice.", () => void client.invalidateQueries({ queryKey: ["recurring-invoices"] }));

  const refresh = () => client.invalidateQueries({ queryKey: ["recurring-invoices"] });
  const generate = async (item: RecurringInvoice) => {
    try {
      const reply = await api.post<{ invoice_id: number; invoice_number: string }>(`${API}/${item.id}/generate`, { force: true });
      await refresh();
      toast(t("Invoice {number} generated successfully", { number: reply.invoice_number }));
      await navigate(`/invoices/${reply.invoice_id}`);
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Failed to generate invoice"), { tone: "bad" });
    }
  };
  const remove = async () => {
    if (!deleting) return;
    await api.post(`${API}/${deleting.id}/delete`, {});
    await refresh();
    toast(t("Recurring invoice deleted successfully"));
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Recurring Invoices")}
        sub={t("Automate invoice generation for subscription-based billing")}
        actions={<LinkButton to="/recurring-invoices/new" variant="primary">{t("Create Recurring Invoice")}</LinkButton>}
      />
      <DataTable<RecurringInvoice>
        id="recurring-invoices"
        load={(params) =>
          api.get<Page<RecurringInvoice>>(API, { ...params, sort: params.sort || "next_run_date" })
        }
        filters={[
          {
            name: "is_active",
            label: t("Status"),
            options: [
              { value: "true", label: t("Active") },
              { value: "false", label: t("Inactive") },
            ],
          },
        ]}
        rowLink={(item) => `/recurring-invoices/${item.id}`}
        columns={[
          { id: "name", label: t("Name"), sort: true, render: (item) => item.name },
          { id: "project_name", label: t("Project"), render: (item) => item.project_name ?? <span className="muted">—</span> },
          { id: "client_name", label: t("Client"), sort: true, render: (item) => item.client_name },
          { id: "frequency", label: t("Frequency"), render: (item) => scheduleText(item) },
          { id: "next_run_date", label: t("Next Run"), sort: true, render: (item) => <DateText value={item.next_run_date} /> },
          { id: "is_active", label: t("Status"), render: (item) => <StatusBadge active={item.is_active} /> },
          {
            id: "actions",
            label: t("Actions"),
            render: (item) => (
              <span className="row">
                <LinkButton to={`/recurring-invoices/${item.id}/edit`} small>{t("Edit")}</LinkButton>
                <Button small onClick={() => void generate(item)}>{t("Generate Now")}</Button>
                <Button small variant="danger" onClick={() => setDeleting(item)}>{t("Delete")}</Button>
              </span>
            ),
          },
        ]}
        empty={{
          title: t("No Recurring Invoices Yet"),
          text: t("Automate invoice generation for subscription or repeat billing. Create your first recurring invoice template to get started!"),
          action: <LinkButton to="/recurring-invoices/new" variant="primary">{t("Create Recurring Invoice")}</LinkButton>,
        }}
      />
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Recurring Invoice")}
        lost={t("The template is removed. Invoices it made stay. This cannot be undone.")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
