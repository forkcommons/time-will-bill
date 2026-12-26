import { t, type Field, type Values } from "../../kit";
import type { ClientDetail, CustomFieldDef } from "./types/index.ts";

/** The fields of the client form. Custom field definitions and reminder policies come from the program. */
export function clientFields(defs: CustomFieldDef[], edit: boolean, policies: { value: string; label: string }[]): Field[] {
  const fields: Field[] = [
    { name: "name", label: t("Client Name"), type: "text", required: true, maxLength: 200, placeholder: t("Enter client name") },
    {
      name: "default_hourly_rate",
      label: t("Default Hourly Rate"),
      type: "money",
      placeholder: t("e.g. 75.00"),
      help: t("This rate will be automatically filled when creating projects for this client"),
    },
    {
      name: "billable",
      label: t("Billable client"),
      type: "switch",
      help: t("When unchecked, projects and time entries for this client cannot be marked billable. Existing projects are updated automatically."),
    },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Brief description of the client or project scope") },
    {
      name: "prepaid_hours_monthly",
      label: t("Monthly Prepaid Hours"),
      type: "number",
      placeholder: t("e.g. 50"),
      help: t("Leave empty if this client has no prepaid allocation."),
    },
    {
      name: "prepaid_reset_day",
      label: t("Prepaid Reset Day"),
      type: "number",
      help: t("Day of the month when prepaid hours reset (1-28)."),
    },
    { name: "contact_person", label: t("Contact Person"), type: "text", placeholder: t("Primary contact name") },
    { name: "email", label: t("Email"), type: "text", placeholder: t("contact@client.com") },
    { name: "phone", label: t("Phone"), type: "text", placeholder: t("+1 (555) 123-4567") },
    { name: "address", label: t("Address"), type: "textarea", placeholder: t("Client address") },
    { name: "street", label: t("Street"), type: "text", placeholder: t("Street and number") },
    { name: "postcode", label: t("Postcode"), type: "text" },
    { name: "city", label: t("City"), type: "text" },
    { name: "country", label: t("Country (two letters)"), type: "text", maxLength: 2, placeholder: t("AT") },
    { name: "vat_id", label: t("VAT ID"), type: "text", placeholder: t("ATU12345678") },
    { name: "leitweg_id", label: t("Leitweg-ID (XRechnung BT-10)"), type: "text", placeholder: t("993-1234567890-00") },
    {
      name: "sdi_codice_destinatario",
      label: t("SDI Codice Destinatario (FatturaPA)"),
      type: "text",
      maxLength: 7,
      placeholder: t("0000000"),
      help: t("6 characters = public administration (FPA12); 7 characters = B2B (FPR12). Use 0000000 with PEC."),
    },
    { name: "pec_email", label: t("PEC email (FatturaPA)"), type: "text", placeholder: t("client@pec.example.it") },
    { name: "codice_fiscale", label: t("Codice Fiscale"), type: "text", maxLength: 16 },
    { name: "provincia", label: t("Provincia (IT)"), type: "text", maxLength: 2, placeholder: t("MI") },
  ];
  for (const def of defs) {
    fields.push({
      name: `custom_field_${def.field_key}`,
      label: def.label,
      type: "text",
      required: def.is_mandatory,
      help: def.description ?? undefined,
      placeholder: t("Enter value"),
    });
  }
  if (edit) {
    fields.push(
      {
        name: "portal_enabled",
        label: t("Enable Client Portal"),
        type: "switch",
        help: t("Clients can log in with their own credentials to view projects, invoices, and time entries."),
      },
      {
        name: "portal_issues_enabled",
        label: t("Enable Issue Reporting"),
        type: "switch",
        showIf: (v) => Boolean(v.portal_enabled),
        help: t("Allow clients to report bugs and issues through the portal"),
      },
      {
        name: "portal_username",
        label: t("Portal Username"),
        type: "text",
        showIf: (v) => Boolean(v.portal_enabled),
        help: t("Unique username for portal login"),
      },
      {
        name: "portal_password",
        label: t("Portal Password"),
        type: "password",
        showIf: (v) => Boolean(v.portal_enabled),
        placeholder: t("Leave empty to keep current password"),
        help: t("Set a new password or leave empty to keep current"),
      },
      {
        name: "custom_domain",
        label: t("Custom portal domain"),
        type: "text",
        showIf: (v) => Boolean(v.portal_enabled),
        placeholder: t("portal.client.com"),
      },
      {
        name: "reminder_policy_id",
        label: t("Invoice Reminder Policy"),
        type: "choice",
        options: policies,
        placeholder: t("Use system default"),
        help: t("Override the reminder schedule for invoices sent to this client."),
      },
    );
  }
  return fields;
}

/** The values of the form from a saved client. */
export function clientValues(detail: ClientDetail): Values {
  const c = detail.client;
  const values: Values = {
    name: c.name,
    default_hourly_rate: c.default_hourly_rate,
    billable: c.billable,
    description: c.description,
    prepaid_hours_monthly: c.prepaid_hours_monthly,
    prepaid_reset_day: c.prepaid_reset_day,
    contact_person: c.contact_person,
    email: c.email,
    phone: c.phone,
    address: c.address,
    street: c.street,
    postcode: c.postcode,
    city: c.city,
    country: c.country,
    vat_id: c.vat_id,
    leitweg_id: c.leitweg_id,
    sdi_codice_destinatario: c.sdi_codice_destinatario,
    pec_email: c.pec_email,
    codice_fiscale: c.codice_fiscale,
    provincia: c.provincia,
    portal_enabled: c.portal_enabled,
    portal_issues_enabled: c.portal_issues_enabled,
    portal_username: c.portal_username,
    portal_password: "",
    custom_domain: c.custom_domain,
    reminder_policy_id: c.reminder_policy_id === null ? "" : String(c.reminder_policy_id),
  };
  for (const def of detail.custom_field_definitions) {
    values[`custom_field_${def.field_key}`] = c.custom_fields[def.field_key] ?? "";
  }
  return values;
}

/** The body the program expects: custom fields collected, whole numbers as numbers. */
export function clientBody(values: Values): Record<string, unknown> {
  const out: Record<string, unknown> = { ...values };
  const fields: Record<string, string> = {};
  for (const [key, value] of Object.entries(out)) {
    if (key.startsWith("custom_field_")) {
      delete out[key];
      if (value !== null && value !== undefined && String(value).trim() !== "") fields[key.slice("custom_field_".length)] = String(value).trim();
    }
  }
  out.custom_fields = fields;
  const day = out.prepaid_reset_day;
  if (day === null || day === undefined || day === "") out.prepaid_reset_day = null;
  else out.prepaid_reset_day = Number(day);
  const policy = out.reminder_policy_id;
  if (policy === null || policy === undefined || policy === "") out.reminder_policy_id = null;
  else out.reminder_policy_id = Number(policy);
  return out;
}

export function reminderPolicyOptions(policies: { id: number; name: string; is_default: boolean }[]) {
  return policies.map((p) => ({ value: String(p.id), label: p.is_default ? `${p.name} (${t("default")})` : p.name }));
}
