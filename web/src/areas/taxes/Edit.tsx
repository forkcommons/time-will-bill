import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, ConfirmDelete, ErrorBox, Form, Loading, PageHead, t, useToast, type Field, type Values } from "../../kit";
import { taxRulesApi } from "./List.tsx";
import type { Choice, Choices, TaxRule } from "./types/index.ts";

const options = (list: Choice[]) => list.map((c) => ({ value: String(c.id), label: c.name }));

const fields = (choices: Choices): Field[] => [
  { name: "name", label: t("Name"), type: "text", required: true, maxLength: 100, placeholder: t("For example: VAT standard rate") },
  { name: "rate_percent", label: t("Rate (%)"), type: "number", required: true, help: t("From 0 to 100, with up to four decimals.") },
  { name: "project_id", label: t("Project"), type: "choice", placeholder: t("No project"), options: options(choices.projects), help: t("A rule for a project goes before a rule for its client.") },
  { name: "client_id", label: t("Client"), type: "choice", placeholder: t("No client"), options: options(choices.clients) },
  { name: "start_date", label: t("Valid from"), type: "date", help: t("Compared with the date of the bill. Leave empty for no limit.") },
  { name: "end_date", label: t("Valid until"), type: "date" },
  { name: "active", label: t("Active"), type: "switch" },
  { name: "tax_code", label: t("Tax code"), type: "text", maxLength: 50 },
  { name: "country", label: t("Country code"), type: "text", maxLength: 2 },
  { name: "region", label: t("Region"), type: "text", maxLength: 50 },
  { name: "compound", label: t("Compound"), type: "switch", help: t("Kept with the rule as a note. It does not change the sums of a bill.") },
  { name: "inclusive", label: t("Prices include tax"), type: "switch", help: t("Kept with the rule as a note. It does not change the sums of a bill.") },
];

/** New rule at /tax-rules/new, else the rule of the address. */
export default function TaxRuleEdit() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const choices = useQuery({ queryKey: ["tax_rules", "choices"], queryFn: () => api.get<Choices>(`${taxRulesApi}/choices`) });
  const rule = useQuery({ queryKey: ["tax_rules", "one", id], queryFn: () => api.get<TaxRule>(`${taxRulesApi}/${id}`), enabled: id !== undefined });
  const error = choices.error ?? rule.error;
  if (!choices.data || (id !== undefined && !rule.data)) return error ? <ErrorBox error={error} /> : <Loading />;

  const done = async (message: string) => {
    toast(message);
    await navigate("/tax-rules");
    await client.invalidateQueries({ queryKey: ["tax_rules"], predicate: (q) => q.queryKey[1] !== "one" });
    client.removeQueries({ queryKey: ["tax_rules", "one"] });
  };
  const save = async (values: Values) => {
    if (id === undefined) {
      await api.post(taxRulesApi, values);
      await done(t("Tax rule created."));
    } else {
      await api.put(`${taxRulesApi}/${id}`, values);
      await done(t("Tax rule saved."));
    }
  };
  const remove = async () => {
    await api.del(`${taxRulesApi}/${id}`);
    await done(t("Tax rule deleted."));
  };
  return (
    <>
      <PageHead
        title={id === undefined ? t("New tax rule") : t("Edit tax rule")}
        back={{ to: "/tax-rules", label: t("Tax rules") }}
        actions={id === undefined ? undefined : <Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>}
      />
      <Card>
        <Form
          fields={fields(choices.data)}
          values={rule.data ? { ...rule.data } : { active: true }}
          submitLabel={id === undefined ? t("Create rule") : t("Save changes")}
          onCancel={() => void navigate("/tax-rules")}
          onSubmit={save}
        />
      </Card>
      <ConfirmDelete open={asking} title={t("Delete tax rule")} lost={t("The rule is lost. Bills that have its rate keep it until their sums are worked out again.")} onClose={() => setAsking(false)} onDelete={remove} />
    </>
  );
}
