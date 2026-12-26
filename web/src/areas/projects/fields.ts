import { t, type Field, type Values } from "../../kit";
import { billingTypes } from "./parts.tsx";
import type { ClientOption, CustomFieldDef } from "./types/index.ts";

export function projectFields(clients: ClientOption[], defs: CustomFieldDef[], withMembers = false, people: { id: number; name: string }[] = []): Field[] {
  const fields: Field[] = [
    { name: "name", label: t("Project Name"), type: "text", required: true, maxLength: 200, placeholder: t("e.g. Website rebuild") },
    { name: "code", label: t("Project Code"), type: "text", maxLength: 20, help: t("Optional short code shown on cards, like ABC") },
    {
      name: "client_id",
      label: t("Client"),
      type: "choice",
      required: true,
      options: clients.map((c) => ({ value: String(c.id), label: c.name })),
    },
    { name: "description", label: t("Description"), type: "textarea", help: t("Optional. Context, goals and what to deliver.") },
    {
      name: "billing_type",
      label: t("How do you bill this project?"),
      type: "choice",
      required: true,
      options: billingTypes(),
      help: t("A non-billable client makes every project not billable."),
    },
    {
      name: "hourly_rate",
      label: t("Hourly Rate"),
      type: "money",
      showIf: (v) => v.billing_type !== "nonbillable",
      help: t("Leave empty for the client's rate or a person's override."),
    },
    { name: "billing_ref", label: t("Billing Reference"), type: "text", maxLength: 100, placeholder: t("PO number or contract reference") },
    { name: "budget_amount", label: t("Budget Amount"), type: "money" },
    { name: "budget_threshold_percent", label: t("Alert Threshold (%)"), type: "number", help: t("Tell me when this share of the budget is used") },
    { name: "color", label: t("Chart Color"), type: "color", help: t("Color of this project on charts") },
  ];
  if (withMembers) {
    fields.push({
      name: "members",
      label: t("People Who May Track Time"),
      type: "multi",
      options: people.map((p) => ({ value: String(p.id), label: p.name })),
      help: t("Leave empty so everyone who may log time can. With people chosen, only they may log time on this project."),
    });
  }
  for (const def of defs) {
    fields.push({
      name: `custom_field_${def.field_key}`,
      label: def.label,
      type: "text",
      required: def.is_mandatory,
      help: def.description ?? undefined,
      maxLength: 500,
    });
  }
  return fields;
}

/** The custom field values from the form, with the keys that were not shown kept. */
export function collectCustomFields(values: Values, defs: CustomFieldDef[], previous: Record<string, unknown> = {}): Record<string, unknown> {
  const out: Record<string, unknown> = { ...previous };
  for (const def of defs) {
    const value = values[`custom_field_${def.field_key}`];
    if (value === null || value === undefined || value === "") delete out[def.field_key];
    else out[def.field_key] = value;
  }
  return out;
}

export function projectBody(values: Values, defs: CustomFieldDef[], previousFields: Record<string, unknown> = {}): Record<string, unknown> {
  const { members: _members, ...rest } = values;
  const body: Record<string, unknown> = { ...rest };
  if (defs.length || Object.keys(previousFields).length) {
    body.custom_fields = collectCustomFields(values, defs, previousFields);
  }
  return body;
}

export function projectValues(project: {
  name: string;
  code: string | null;
  client_id: number;
  description: string | null;
  billing_type: string;
  hourly_rate: number | null;
  billing_ref: string | null;
  budget_amount: number | null;
  budget_threshold_percent: number;
  color: string | null;
  custom_fields: Record<string, unknown>;
}, defs: CustomFieldDef[], memberIds: number[] = []): Values {
  const values: Values = {
    name: project.name,
    code: project.code ?? "",
    client_id: String(project.client_id),
    description: project.description ?? "",
    billing_type: project.billing_type,
    hourly_rate: project.hourly_rate,
    billing_ref: project.billing_ref ?? "",
    budget_amount: project.budget_amount,
    budget_threshold_percent: project.budget_threshold_percent,
    color: project.color ?? "",
    members: memberIds.map(String),
  };
  for (const def of defs) {
    const value = project.custom_fields?.[def.field_key];
    values[`custom_field_${def.field_key}`] = value === null || value === undefined ? "" : String(value);
  }
  return values;
}
