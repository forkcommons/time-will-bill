import { useQuery } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Card, ErrorBox, Form, Loading, PageHead, Row, Stack, t,
  type Field, type Values,
} from "../../kit";
import { invoicesApi, layouts, vatCategories } from "./parts.tsx";
import type { StepOneView } from "./types/index.ts";

/** Step 1 of a draft bill: its period, projects, hours layout and header. */
export default function StepOne() {
  const { id } = useParams();
  const navigate = useNavigate();
  const base = `${invoicesApi}/${id}`;
  const query = useQuery({ queryKey: ["invoices", "step-1", id], queryFn: () => api.get<StepOneView>(`${base}/step-1`) });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const view = query.data;
  const fields: Field[] = [
    { name: "issue_date", label: t("Issue date"), type: "date", required: true },
    { name: "due_date", label: t("Due date"), type: "date", required: true },
    { name: "currency_code", label: t("Currency"), type: "text", maxLength: 3 },
    { name: "tax_rate", label: t("Tax rate (%)"), type: "number" },
    { name: "tax2_rate", label: t("Second tax rate (%)"), type: "number" },
    { name: "tax2_compound", label: t("The second tax is computed on the first"), type: "switch" },
    { name: "vat_category", label: t("VAT category"), type: "choice", options: vatCategories() },
    { name: "vat_exemption_reason", label: t("Reason for no VAT"), type: "text" },
    { name: "vat_exemption_code", label: t("Exemption code"), type: "text" },
    { name: "cig", label: t("CIG code (Italy)"), type: "text" },
    { name: "cup", label: t("CUP code (Italy)"), type: "text" },
    { name: "buyer_reference", label: t("Buyer reference"), type: "text" },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "terms", label: t("Terms"), type: "textarea" },
    { name: "project_ids", label: t("Projects"), type: "multi", options: view.projects.map((p) => ({ value: p.id, label: p.name })), help: t("None chosen and no project bill: every project is left out.") },
    { name: "no_project", label: t("A bill without a project (only hours logged on the client)"), type: "switch" },
    { name: "client_entries", label: t("Include hours logged on the client itself"), type: "switch" },
    { name: "from", label: t("Work from"), type: "date" },
    { name: "to", label: t("Work to"), type: "date" },
    { name: "hours_layout", label: t("Group hours"), type: "choice", options: layouts() },
    { name: "line_template", label: t("Text of the lines"), type: "text", help: t("Placeholders: date, project, task, person, note, each in braces.") },
    { name: "costs_layout", label: t("Show the costs"), type: "choice", options: [
      { value: "by_cost", label: t("By cost") }, { value: "by_category", label: t("By category") }, { value: "one_line", label: t("As one line") },
    ] },
    ...(view.series
      ? ([
          { name: "number_from_series", label: t("Assign from the series when issued"), type: "switch", help: t("On: the draft goes back to DRAFT and the series numbers it when issued.") },
          { name: "number_set_now", label: t("Set the number now"), type: "switch" },
          { name: "invoice_number", label: t("Invoice number"), type: "text" },
          { name: "printed_number", label: t("Printed as"), type: "text" },
        ] as Field[])
      : ([
          { name: "invoice_number", label: t("Invoice number"), type: "text" },
          { name: "printed_number", label: t("Printed as"), type: "text" },
        ] as Field[])),
    ...(view.manual_lines.length
      ? ([{
          name: "remove_line_ids", label: t("Lines added by hand to remove"), type: "multi",
          options: view.manual_lines.map((line) => ({ value: line.id, label: `${line.description} – ${line.amount}` })),
        }] as Field[])
      : []),
  ];
  const save = async (values: Values) => {
    const body: Record<string, unknown> = { ...values };
    body.project_ids = ((values.project_ids as (string | number)[] | undefined) ?? []).map(Number);
    if (Array.isArray(values.remove_line_ids)) body.remove_line_ids = (values.remove_line_ids as (string | number)[]).map(Number);
    for (const name of ["tax_rate", "tax2_rate", "no_project", "client_entries", "tax2_compound", "number_from_series", "number_set_now"]) {
      if (body[name] === "" || body[name] === null) delete body[name];
    }
    await api.post(`${base}/step-1`, body);
    await navigate(`/invoices/${id}`);
  };
  const money = (value: number) => value.toFixed(2);
  return (
    <Stack gap="large">
      <PageHead title={t("Step 1 of {number}", { number: view.number })} back={{ to: `/invoices/${id}`, label: t("Invoice") }}
        sub={<span data-raw="">{view.client_name}</span>} />
      {view.warnings.length > 0 && (
        <Card title={t("Before you save")}>
          <Stack>
            {view.warnings.map((w) => <p key={`${w.kind}-${w.text}`} className="muted" data-raw="">{w.text}</p>)}
          </Stack>
        </Card>
      )}
      {view.manual_lines.length > 0 && (
        <Card title={t("Lines added by hand")}>
          <Stack>
            {view.manual_lines.map((line) => (
              <Row key={line.id}>
                <span data-raw="">{line.description}</span>
                <span className="muted" data-raw="">{money(line.amount)} {view.currency_code}</span>
              </Row>
            ))}
          </Stack>
        </Card>
      )}
      <Card>
        <Form
          fields={fields}
          values={{
            ...view,
            project_ids: view.project_ids,
            tax_rate: view.tax_rate,
            tax2_rate: view.tax2_rate,
            from: view.from ?? "",
            to: view.to ?? "",
            costs_layout: view.costs_layout === "cost" ? "by_cost" : view.costs_layout,
          }}
          onSubmit={save}
          submitLabel={t("Save step 1")}
          noGuard
        >
          {view.series && view.gap_warning && <p className="muted" data-raw="">{view.gap_warning}</p>}
          {view.series && <p className="muted">{t("Number when issued: {number}", { number: view.number })}</p>}
        </Form>
      </Card>
    </Stack>
  );
}
