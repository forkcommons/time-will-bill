import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, PageHead, Stack, t, useSettings, useToast, type Field, type Values } from "../../kit";
import { currencyOptions, leadStatusOptions, leadsApi } from "./parts.tsx";
import type { Lead } from "./types/index.ts";

/** The fields of a lead, as the old `leads/form.html`. */
export function leadFields(office: string | undefined, current?: string | null): Field[] {
  return [
    { name: "first_name", label: t("First Name"), type: "text", required: true },
    { name: "last_name", label: t("Last Name"), type: "text", required: true },
    { name: "company_name", label: t("Company Name"), type: "text" },
    { name: "email", label: t("Email"), type: "text" },
    { name: "phone", label: t("Phone"), type: "text" },
    { name: "title", label: t("Title"), type: "text" },
    { name: "source", label: t("Source"), type: "text", placeholder: t("Website, referral, ad...") },
    { name: "status", label: t("Status"), type: "choice", required: true, options: leadStatusOptions() },
    { name: "score", label: t("Lead Score"), type: "number", help: t("From 0 to 100") },
    { name: "estimated_value", label: t("Estimated Value"), type: "number" },
    { name: "currency_code", label: t("Currency"), type: "choice", required: true, options: currencyOptions(office, current) },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "tags", label: t("Tags"), type: "tags", help: t("Comma-separated tags") },
  ];
}

export function leadBody(values: Values): Record<string, unknown> {
  return {
    first_name: values.first_name,
    last_name: values.last_name,
    company_name: values.company_name,
    email: values.email,
    phone: values.phone,
    title: values.title,
    source: values.source,
    status: values.status,
    score: values.score === null || values.score === "" || values.score === undefined ? 0 : Number(values.score),
    estimated_value: values.estimated_value,
    currency_code: values.currency_code,
    notes: values.notes,
    tags: Array.isArray(values.tags) ? values.tags : String(values.tags ?? ""),
  };
}

export default function LeadCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  return (
    <Stack gap="large">
      <PageHead title={t("Create Lead")} sub={t("Manage lead information")} back={{ to: "/leads", label: t("Leads") }} />
      <Card>
        <Form
          fields={leadFields(settings.currency)}
          values={{ status: "new", score: 0, currency_code: settings.currency ?? "EUR" }}
          submitLabel={t("Save Lead")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/leads")}
          onSubmit={async (values) => {
            const reply = await api.post<{ lead: Lead }>(leadsApi, leadBody(values));
            await client.invalidateQueries({ queryKey: ["leads"] });
            toast(t("Lead created successfully"));
            await navigate(`/leads/${reply.lead.id}`);
          }}
        />
      </Card>
    </Stack>
  );
}
