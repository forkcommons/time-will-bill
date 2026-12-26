import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useSettings, useToast, type Values } from "../../kit";
import { addDays, today } from "../../kit/format.ts";
import { API, templateBody, templateFields, type NamedChoice } from "./parts.tsx";
import type { RecurringInvoice } from "./types/index.ts";

export default function RecurringInvoiceCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const projects = useQuery({
    queryKey: ["recurring-projects"],
    queryFn: () => api.get<{ items: NamedChoice[] }>("/api/v1/projects", { status: "active", per_page: 100 }),
  });
  const clients = useQuery({
    queryKey: ["recurring-clients"],
    queryFn: () => api.get<{ clients: NamedChoice[] }>("/api/v1/clients/options"),
  });
  const defaultDate = addDays(today(typeof settings.timezone === "string" ? settings.timezone : undefined), 1);
  if (projects.isPending || clients.isPending) return <Loading />;
  if (projects.error ?? clients.error) return <ErrorBox error={projects.error ?? clients.error} />;
  const save = async (values: Values) => {
    await api.post<{ recurring_invoice: RecurringInvoice }>(API, templateBody({ ...values }));
    await client.invalidateQueries({ queryKey: ["recurring-invoices"] });
    toast(t("Recurring invoice created successfully"));
    await navigate("/recurring-invoices");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Create Recurring Invoice")}
        sub={t("Set up automated invoice generation")}
        back={{ to: "/recurring-invoices", label: t("Recurring Invoices") }}
      />
      <Card>
        <Form
          fields={templateFields(projects.data?.items ?? [], clients.data?.clients ?? [])}
          values={{
            frequency: "monthly",
            interval: 1,
            next_run_date: defaultDate,
            due_date_days: 30,
            tax_rate: 0,
            tax2_compound: "0",
            auto_send: false,
            auto_include_time_entries: true,
          }}
          submitLabel={t("Create Recurring Invoice")}
          onCancel={() => void navigate("/recurring-invoices")}
          onSubmit={save}
        />
      </Card>
    </Stack>
  );
}
