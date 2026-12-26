import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  api, Button, Card, DateText, Dialog, ErrorBox, Form, Hours, Money, Num, Row, Stack, t,
  type Field, type Values,
} from "../../kit";
import { invoicesApi, layouts, vatCategories } from "./parts.tsx";
import { useAct } from "./act.ts";
import type { Addable, Detail, LineView } from "./types/index.ts";

const lineFields = (): Field[] => [
  { name: "description", label: t("Description"), type: "textarea", required: true },
  { name: "quantity", label: t("Quantity"), type: "number" },
  { name: "unit_price", label: t("Unit price"), type: "number" },
  { name: "tax_rate", label: t("Tax rate (%)"), type: "number", help: t("Empty: the rate of the invoice.") },
  { name: "tax2_applies", label: t("The second tax applies"), type: "switch" },
  { name: "vat_category", label: t("VAT category"), type: "choice", options: vatCategories() },
  { name: "discount_percent", label: t("Discount (%)"), type: "number" },
  { name: "discount_amount", label: t("Discount amount"), type: "number" },
];

const filled = (values: Values) => Object.fromEntries(Object.entries(values).filter(([, v]) => v !== "" && v !== null));

export function Lines({ bill }: { bill: Detail }) {
  const draft = bill.status === "draft";
  const base = `${invoicesApi}/${bill.id}`;
  const { run, error } = useAct();
  const [edit, setEdit] = useState<LineView | "new" | null>(null);
  const [adding, setAdding] = useState(false);
  const [good, setGood] = useState(false);
  const [grouping, setGrouping] = useState(false);
  const [costGrouping, setCostGrouping] = useState(false);
  const money = (value: number) => <Money value={value} currency={bill.currency_code} />;

  const save = async (values: Values) => {
    if (edit === "new") await api.post(`${base}/lines`, filled(values));
    else if (edit) await api.put(`${base}/lines/${edit.id}`, { ...filled(values), bill_tax_rate: values.tax_rate === null });
    setEdit(null);
    await run(async () => undefined, t("Line saved"));
  };

  return (
    <Card
      title={t("Lines")}
      actions={draft && (
        <Row>
          <Button small onClick={() => setEdit("new")}>{t("Add line")}</Button>
          <Button small onClick={() => setAdding(true)}>{t("Add unbilled work")}</Button>
          <Button small onClick={() => setGood(true)}>{t("Add goods")}</Button>
          <Button small onClick={() => setGrouping(true)}>{t("Regroup hours")}</Button>
        <Button small onClick={() => setCostGrouping(true)}>{t("Regroup costs")}</Button>
        </Row>
      )}
    >
      <Stack>
        {Boolean(error) && <ErrorBox error={error} />}
        {!bill.items.length && !bill.other_lines.length && <p className="muted">{t("No lines yet.")}</p>}
        {(bill.items.length > 0 || bill.other_lines.length > 0) && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Description")}</th>
                <th scope="col" className="end">{t("Quantity")}</th>
                <th scope="col" className="end">{t("Unit price")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
                {draft && <th scope="col"><span className="sr-only">{t("Actions")}</span></th>}
              </tr>
            </thead>
            <tbody>
              {bill.items.map((line) => (
                <tr key={line.id}>
                  <td data-label={t("Description")}>
                    <span data-raw="" style={{ whiteSpace: "pre-wrap" }}>{line.description}</span>
                    {line.entries.length > 0 && (
                      <details>
                        <summary>{t("Time entries ({count})", { count: line.entries.length })}</summary>
                        {line.entries.map((entry) => (
                          <Row key={entry.id}>
                            <DateText value={entry.date} />
                            <span data-raw="">{entry.person}</span>
                            <Hours seconds={entry.duration_seconds} />
                            {draft && <Button small onClick={() => run(() => api.del(`${base}/lines/${line.id}/entries/${entry.id}`), t("Back to unbilled"))}>{t("Take off")}</Button>}
                            {draft && <Button small onClick={() => run(() => api.del(`${base}/lines/${line.id}/entries/${entry.id}?non_billable=true`), t("Marked not billable"))}>{t("Not billable")}</Button>}
                          </Row>
                        ))}
                      </details>
                    )}
                  </td>
                  <td data-label={t("Quantity")} className="end"><Num value={line.quantity} /></td>
                  <td data-label={t("Unit price")} className="end">{money(line.unit_price)}</td>
                  <td data-label={t("Amount")} className="end">{money(line.total_amount)}</td>
                  {draft && (
                    <td data-label={t("Actions")}>
                      <Row>
                        <Button small onClick={() => setEdit(line)}>{t("Edit")}</Button>
                        <Button small variant="danger" onClick={() => run(() => api.del(`${base}/lines/${line.id}`), t("Line deleted"))}>{t("Delete")}</Button>
                      </Row>
                    </td>
                  )}
                </tr>
              ))}
              {bill.other_lines.map((line) => (
                <tr key={`${line.kind}-${line.id}`}>
                  <td data-label={t("Description")} data-raw="">{line.description}</td>
                  <td data-label={t("Quantity")} className="end"><Num value={line.quantity} /></td>
                  <td data-label={t("Unit price")} className="end">{money(line.unit_price)}</td>
                  <td data-label={t("Amount")} className="end">{money(line.total_amount)}</td>
                  {draft && (
                    <td data-label={t("Actions")}>
                      <Button small onClick={() => run(() => api.del(`${base}/${line.kind === "expense" ? "expenses" : "goods"}/${line.id}`), t("Taken off the invoice"))}>{t("Take off")}</Button>
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Stack>
      <Dialog title={edit === "new" ? t("Add line") : t("Edit line")} open={edit !== null} onClose={() => setEdit(null)}>
        {edit !== null && <Form fields={lineFields()} values={edit === "new" ? { quantity: 1, tax2_applies: true } : { ...edit }} onSubmit={save} onCancel={() => setEdit(null)} noGuard />}
      </Dialog>
      <Dialog title={t("Regroup hours")} open={grouping} onClose={() => setGrouping(false)}>
        {grouping && (
          <Form
            fields={[
              { name: "hours_layout", label: t("Group hours"), type: "choice", options: layouts() },
              { name: "line_template", label: t("Text of the lines"), type: "text", help: t("Placeholders: date, project, task, person, note, each in braces.") },
              { name: "keep_edited", label: t("Keep the lines changed by hand"), type: "switch" },
              { name: "text_only", label: t("Only write the texts again, keep the lines"), type: "switch" },
            ]}
            values={{ hours_layout: bill.hours_layout, line_template: bill.line_template, keep_edited: true }}
            submitLabel={t("Regroup")}
            onCancel={() => setGrouping(false)}
            noGuard
            onSubmit={async (values) => {
              const { text_only, ...rest } = values;
              await api.post(`${base}/${text_only ? "apply-template" : "regroup"}`, filled(rest));
              setGrouping(false);
              await run(async () => undefined, t("Hours grouped again"));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Regroup costs")} open={costGrouping} onClose={() => setCostGrouping(false)}>
        {costGrouping && (
          <Form
            fields={[
              { name: "costs_layout", label: t("Show the costs"), type: "choice", required: true, options: [{ value: "by_cost", label: t("By cost") }, { value: "by_category", label: t("By category") }, { value: "one_line", label: t("As one line") }] },
              { name: "keep_edited", label: t("Keep the lines changed by hand"), type: "switch" },
            ]}
            values={{ costs_layout: bill.costs_layout ?? "by_cost", keep_edited: true }}
            submitLabel={t("Regroup")}
            onCancel={() => setCostGrouping(false)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/regroup-costs`, values);
              setCostGrouping(false);
              await run(async () => undefined, t("Costs regrouped"));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Add goods")} open={good} onClose={() => setGood(false)}>
        {good && (
          <Form
            fields={[
              { name: "name", label: t("Name"), type: "text", required: true },
              { name: "description", label: t("Description"), type: "textarea" },
              { name: "quantity", label: t("Quantity"), type: "number" },
              { name: "unit_price", label: t("Unit price"), type: "number", required: true },
              { name: "sku", label: t("SKU"), type: "text" },
            ]}
            values={{ quantity: 1 }}
            onCancel={() => setGood(false)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/goods`, filled(values));
              setGood(false);
              await run(async () => undefined, t("Added to the invoice"));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Add unbilled work")} open={adding} onClose={() => setAdding(false)} wide>
        {adding && <AddWork base={base} currency={bill.currency_code} close={() => setAdding(false)} run={run} />}
      </Dialog>
    </Card>
  );
}

function AddWork({ base, currency, close, run }: { base: string; currency: string; close: () => void; run: ReturnType<typeof useAct>["run"] }) {
  const found = useQuery({ queryKey: ["invoices", "addable", base], queryFn: () => api.get<Addable>(`${base}/addable`) });
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [layout, setLayout] = useState("project");
  const [template, setTemplate] = useState("");
  if (!found.data) return found.error ? <ErrorBox error={found.error} /> : <p>{t("Loading…")}</p>;
  const work = found.data;
  const rows: { key: string; kind: string; id: number; label: string; value: React.ReactNode }[] = [
    ...work.entries.map((e) => ({ key: `t${e.id}`, kind: "time_entry_ids", id: e.id, label: e.notes || e.task || e.project || e.person, value: <><DateText value={e.date} /> · <Hours seconds={e.duration_seconds} /></> })),
    ...work.costs.map((c) => ({ key: `c${c.id}`, kind: "cost_ids", id: c.id, label: c.description, value: <Money value={c.amount} currency={c.currency_code} /> })),
    ...work.fees.map((f) => ({ key: `f${f.id}`, kind: "fee_ids", id: f.id, label: f.name, value: <Money value={f.amount} currency={currency} /> })),
    ...work.expenses.map((x) => ({ key: `x${x.id}`, kind: "expense_ids", id: x.id, label: x.title, value: <Money value={x.amount} currency={x.currency_code} /> })),
    ...work.goods.map((g) => ({ key: `g${g.id}`, kind: "good_ids", id: g.id, label: g.name, value: <Money value={g.total_amount} currency={g.currency_code} /> })),
  ];
  const add = async () => {
    const body: Record<string, unknown> = { hours_layout: layout, line_template: template || null };
    for (const row of rows) {
      if (picked.has(row.key)) ((body[row.kind] ??= []) as number[]).push(row.id);
    }
    close();
    await run(() => api.post(`${base}/add`, body), t("Added to the invoice"));
  };
  if (!rows.length) return <p>{t("Nothing unbilled.")}</p>;
  return (
    <Stack>
      {rows.map((row) => (
        <label key={row.key}>
          <input
            type="checkbox"
            checked={picked.has(row.key)}
            onChange={() =>
              setPicked((old) => {
                const next = new Set(old);
                if (!next.delete(row.key)) next.add(row.key);
                return next;
              })
            }
          />{" "}
          <span data-raw="">{row.label}</span> <span className="muted">{row.value}</span>
        </label>
      ))}
      <label>
        {t("Group hours")}{" "}
        <select value={layout} onChange={(e) => setLayout(e.target.value)}>
          {layouts().map((l) => <option key={l.value} value={l.value}>{l.label}</option>)}
        </select>
      </label>
      <label>
        {t("Text of the lines")}{" "}
        <input value={template} data-raw="" onChange={(e) => setTemplate(e.target.value)} />
      </label>
      <Row>
        <Button variant="primary" disabled={!picked.size} onClick={add}>{t("Add to invoice")}</Button>
        <Button onClick={close}>{t("Cancel")}</Button>
      </Row>
    </Stack>
  );
}
