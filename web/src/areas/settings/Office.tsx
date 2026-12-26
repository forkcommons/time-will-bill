import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Card, ErrorBox, Form, Loading, PageHead, Stack, Tabs, t, useToast, type Values } from "../../kit";
import { LogoCard, PageSettingsForm } from "./parts.tsx";
import { companyFields, einvoiceFields, invoiceFields, officeFields, timeEntryFields, timerFields, workFields } from "./pages.ts";

function GeneralTab() {
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["settings", "office"], queryFn: () => api.get<Values>("/api/v1/settings/office") });
  if (q.isPending) return <Loading />;
  if (q.error && !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  const timezone = typeof q.data?.timezone === "string" ? q.data.timezone : undefined;
  const currency = typeof q.data?.currency === "string" ? q.data.currency : undefined;
  return (
    <Form
      fields={officeFields(timezone, currency)}
      values={q.data}
      onSubmit={async (next) => {
        await api.put("/api/v1/settings/office", next);
        await Promise.all([client.invalidateQueries({ queryKey: ["settings", "office"] }), client.invalidateQueries({ queryKey: ["me"] })]);
        toast(t("Saved"));
      }}
    />
  );
}

function CompanyTab() {
  return (
    <Stack gap="large">
      <Card>
        <PageSettingsForm pageId="company" fields={companyFields()} />
      </Card>
      <LogoCard />
    </Stack>
  );
}

export default function OfficeSettings() {
  return (
    <Stack gap="large">
      <PageHead title={t("System Settings")} sub={t("Office name, address, time, money, bills, limits and work.")} />
      <Card>
        <Tabs
          label={t("Settings sections")}
          tabs={[
            { id: "general", label: t("General"), content: <GeneralTab /> },
            { id: "company", label: t("Company"), content: <CompanyTab /> },
            { id: "timers", label: t("Timers"), content: <PageSettingsForm pageId="timers" fields={timerFields()} /> },
            { id: "time_entry", label: t("Time entry"), content: <PageSettingsForm pageId="time_entry" fields={timeEntryFields()} /> },
            { id: "invoices", label: t("Bills and quotes"), content: <PageSettingsForm pageId="invoices" fields={invoiceFields()} /> },
            { id: "einvoice", label: t("E-invoice"), content: <PageSettingsForm pageId="einvoice" fields={einvoiceFields()} /> },
            { id: "work", label: t("Work, AI and backup"), content: <PageSettingsForm pageId="work" fields={workFields()} /> },
          ]}
        />
      </Card>
    </Stack>
  );
}
