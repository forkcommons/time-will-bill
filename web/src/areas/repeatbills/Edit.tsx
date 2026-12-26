import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, ConfirmDelete, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { API, templateBody, templateFields, templateValues, type NamedChoice } from "./parts.tsx";
import type { RecurringInvoice } from "./types/index.ts";

export default function RecurringInvoiceEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const item = useQuery({
    queryKey: ["recurring-invoices", "one", id],
    queryFn: () => api.get<{ recurring_invoice: RecurringInvoice }>(`${API}/${id}`),
  });
  const projects = useQuery({
    queryKey: ["recurring-projects"],
    queryFn: () => api.get<{ items: NamedChoice[] }>("/api/v1/projects", { status: "active", per_page: 100 }),
  });
  const clients = useQuery({
    queryKey: ["recurring-clients"],
    queryFn: () => api.get<{ clients: NamedChoice[] }>("/api/v1/clients/options"),
  });
  if (item.isPending || projects.isPending || clients.isPending) return <Loading />;
  if (item.error ?? projects.error ?? clients.error) return <ErrorBox error={item.error ?? projects.error ?? clients.error} />;
  const ri = item.data.recurring_invoice;
  const save = async (values: Values) => {
    await api.put(`${API}/${ri.id}`, templateBody({ ...values }, { is_active: ri.is_active }));
    await client.invalidateQueries({ queryKey: ["recurring-invoices"] });
    toast(t("Recurring invoice updated successfully"));
    await navigate(`/recurring-invoices/${ri.id}`);
  };
  const remove = async () => {
    await api.post(`${API}/${ri.id}/delete`, {});
    toast(t("Recurring invoice deleted successfully"));
    await client.invalidateQueries({ queryKey: ["recurring-invoices"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === id) });
    await navigate("/recurring-invoices");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Recurring Invoice")}
        sub={ri.name}
        back={{ to: `/recurring-invoices/${ri.id}`, label: t("Recurring Invoice") }}
        actions={<Button variant="danger" onClick={() => setAsking(true)}>{t("Delete Recurring Invoice")}</Button>}
      />
      <Card>
        <Form
          fields={[
            ...templateFields(projects.data?.items ?? [], clients.data?.clients ?? []),
            { name: "is_active", label: t("Active"), type: "switch" },
          ]}
          values={{ ...templateValues(ri, { next_run_date: ri.next_run_date }), is_active: ri.is_active }}
          submitLabel={t("Update Recurring Invoice")}
          onCancel={() => void navigate(`/recurring-invoices/${ri.id}`)}
          onSubmit={save}
        />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Recurring Invoice")}
        lost={t("The template is removed. Invoices it made stay. This cannot be undone.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
