import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useSees,
  api, Button, Card, ConfirmDelete, DateText, Dialog, ErrorBox, Form, Hours, Money, Num, Row, Stack, t, tn, toFormData,
  type Field, type Values,
} from "../../kit";
import { hoursText, invoicesApi, layouts, vatCategories } from "./parts.tsx";
import { useAct } from "./act.ts";
import type { FormContext } from "./context.ts";
import type { Addable, Detail, Good, LineView, NotLoggedRow } from "./types/index.ts";

const lineFields = (stock: { items: { value: string; label: string }[]; warehouses: { value: string; label: string }[] }, kind: string): Field[] => [
  { name: "description", label: t("Description"), type: "textarea", required: true },
  { name: "quantity", label: t("Quantity"), type: "number" },
  { name: "unit_price", label: t("Unit price"), type: "number" },
  { name: "tax_rate", label: t("Tax rate (%)"), type: "number", help: t("Empty: the rate of the invoice.") },
  { name: "tax2_applies", label: t("The second tax applies"), type: "switch" },
  { name: "vat_category", label: t("VAT category"), type: "choice", options: vatCategories() },
  { name: "discount_percent", label: t("Discount (%)"), type: "number" },
  { name: "discount_amount", label: t("Discount amount"), type: "number" },
  ...(kind === "manual"
    ? ([
        { name: "stock_item_id", label: t("Stock item"), type: "choice", options: stock.items, placeholder: t("Not from stock") },
        { name: "warehouse_id", label: t("Warehouse"), type: "choice", options: stock.warehouses, placeholder: t("Choose a warehouse") },
      ] as Field[])
    : []),
];

const filled = (values: Values) => Object.fromEntries(Object.entries(values).filter(([, v]) => v !== "" && v !== null));

interface Category { id: number; name: string }
interface InventoryChoices { items: { id: number; sku: string; name: string }[]; warehouses: { id: number; code: string; name: string }[] }

export function Lines({ bill }: { bill: Detail }) {
  const sees = useSees();
  const draft = bill.status === "draft";
  const base = `${invoicesApi}/${bill.id}`;
  const { run, error } = useAct();
  const [edit, setEdit] = useState<LineView | "new" | null>(null);
  const [adding, setAdding] = useState(false);
  const [good, setGood] = useState(false);
  const [editGood, setEditGood] = useState<Good | null>(null);
  const [grouping, setGrouping] = useState(false);
  const [costGrouping, setCostGrouping] = useState(false);
  const [logCost, setLogCost] = useState(false);
  const [logExpense, setLogExpense] = useState(false);
  const [billFor, setBillFor] = useState<number | null>(null);
  const [linkCost, setLinkCost] = useState<number | null>(null);
  const [receiptFor, setReceiptFor] = useState<number | null>(null);
  const [missing, setMissing] = useState<NotLoggedRow | null>(null);
  const [recurring, setRecurring] = useState<NotLoggedRow | null>(null);
  const [showNew, setShowNew] = useState(false);
  const [deleting, setDeleting] = useState<{ title: string; lost: string; action: () => Promise<unknown>; done: string } | null>(null);
  const money = (value: number, currency = bill.currency_code) => <Money value={value} currency={currency} />;
  const rate = (value: number) => <Money value={value} currency={bill.currency_code} rate />;

  const addable = useQuery({
    queryKey: ["invoices", "addable", base],
    queryFn: () => api.get<Addable>(`${base}/addable`),
    enabled: draft,
  });
  // Entries of this invoice's period logged after the draft was made (old "new entries" box).
  const newEntries = (addable.data?.new_entry_ids ?? [])
    .map((entryId) => addable.data?.entries.find((entry) => entry.id === entryId))
    .filter((entry): entry is NonNullable<typeof entry> => Boolean(entry));
  const newHours = newEntries.reduce((sum, entry) => sum + entry.duration_seconds, 0) / 3600;

  const context = useQuery({
    queryKey: ["invoices", "form", "lines", bill.id],
    queryFn: () => api.get<FormContext>(`${invoicesApi}/form-context`, { invoice_id: bill.id }),
    enabled: draft && (logCost || logExpense),
  });
  const categories = useQuery({
    queryKey: ["invoices", "expense-categories"],
    queryFn: () => api.get<{ expense_categories: Category[] }>("/api/v1/expense-categories"),
    enabled: draft && (logCost || logExpense || Boolean(missing)),
  });
  const inventory = useQuery({
    queryKey: ["invoices", "inventory-choices"],
    queryFn: () => api.get<InventoryChoices>("/api/v1/inventory/choices"),
    enabled: draft && edit !== null,
  });
  const notLogged = useQuery({
    queryKey: ["invoices", "not-logged", bill.id],
    queryFn: () => api.get<{ rows: NotLoggedRow[] }>(`${base}/costs/not-logged`),
    enabled: draft,
  });

  const save = async (values: Values) => {
    if (edit === "new") await api.post(`${base}/lines`, filled(values));
    else if (edit) {
      const body: Values = { ...filled(values), bill_tax_rate: values.tax_rate === null };
      if (edit.kind === "manual") {
        body.stock_item_id = values.stock_item_id === "" ? null : values.stock_item_id ?? null;
        body.warehouse_id = values.warehouse_id === "" ? null : values.warehouse_id ?? null;
      }
      await api.put(`${base}/lines/${edit.id}`, body);
    }
    setEdit(null);
    await run(async () => undefined, t("Line saved"));
  };

  const stockChoices = {
    items: (inventory.data?.items ?? []).map((x) => ({ value: String(x.id), label: `${x.sku} · ${x.name}` })),
    warehouses: (inventory.data?.warehouses ?? []).map((x) => ({ value: String(x.id), label: `${x.code} · ${x.name}` })),
  };
  const projectOptions = (context.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name }));
  const categoryOptions = (categories.data?.expense_categories ?? []).map((c) => ({ value: String(c.id), label: c.name }));
  const missingRows = notLogged.data?.rows ?? [];

  return (
    <>
      <Card
        title={t("Lines")}
        actions={draft && (
          <Row>
            <Button small onClick={() => setEdit("new")}>{t("Add line")}</Button>
            <Button small onClick={() => setAdding(true)}>{t("Add unbilled work")}</Button>
            <Button small onClick={() => setGood(true)}>{t("Add goods")}</Button>
            <Button small onClick={() => setLogCost(true)}>{t("Log a cost")}</Button>
            <Button small onClick={() => setLogExpense(true)}>{t("Log an expense")}</Button>
            <Button small onClick={() => setGrouping(true)}>{t("Regroup hours")}</Button>
            <Button small onClick={() => setCostGrouping(true)}>{t("Regroup costs")}</Button>
          </Row>
        )}
      >
        <Stack>
          {Boolean(error) && <ErrorBox error={error} />}
          {draft && newEntries.length > 0 && (
            <section id="newEntries">
              <Stack gap="small">
                <Row between>
                  <p>
                    <strong>
                      {tn(
                        "{num} new entry in this invoice's period",
                        "{num} new entries in this invoice's period",
                        newEntries.length,
                        { num: newEntries.length },
                      )}
                    </strong>{" "}
                    ({hoursText(newHours)} h), {t("logged after the draft was created.")}
                  </p>
                  <Row>
                    <Button small onClick={() => setShowNew((shown) => !shown)}>
                      {showNew ? t("Hide") : t("Show")}
                    </Button>
                    <Button
                      small
                      variant="primary"
                      onClick={() =>
                        void run(
                          () => api.post(`${base}/add`, { time_entry_ids: newEntries.map((entry) => entry.id) }),
                          t("Added to the invoice"),
                        )
                      }
                    >
                      {t("Add to matching lines")}
                    </Button>
                  </Row>
                </Row>
                {showNew && (
                  <table className="cards">
                    <thead>
                      <tr>
                        <th scope="col">{t("Date")}</th>
                        <th scope="col">{t("Person")}</th>
                        <th scope="col">{t("Project")}</th>
                        <th scope="col">{t("Task")}</th>
                        <th scope="col">{t("Notes")}</th>
                        <th scope="col" className="end">{t("Hours")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {newEntries.map((entry) => (
                        <tr key={entry.id}>
                          <td data-label={t("Date")}><DateText value={entry.date} /></td>
                          <td data-label={t("Person")} data-raw="">{entry.person}</td>
                          <td data-label={t("Project")} data-raw="">{entry.project ?? ""}</td>
                          <td data-label={t("Task")} data-raw="">{entry.task ?? ""}</td>
                          <td data-label={t("Notes")} data-raw="">{entry.notes ?? ""}</td>
                          <td data-label={t("Hours")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
              </Stack>
            </section>
          )}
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
                      {line.stock_item_id !== null && (
                        <span className="muted">
                          {" · "}
                          {line.stock_left !== null
                            ? t("{count} in stock", { count: line.stock_left })
                            : t("From stock")}
                        </span>
                      )}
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
                    <td data-label={t("Unit price")} className="end">{rate(line.unit_price)}</td>
                    <td data-label={t("Amount")} className="end">{money(line.total_amount)}</td>
                    {draft && (
                      <td data-label={t("Actions")}>
                        <Row>
                          <Button small onClick={() => setEdit(line)}>{t("Edit")}</Button>
                          <Button
                            small
                            variant="danger"
                            onClick={() =>
                              setDeleting({
                                title: t("Delete line"),
                                lost:
                                  line.kind === "cost"
                                    ? t("Remove this line? Its costs go back to Unbilled.")
                                    : line.entries.length
                                      ? t("Remove this line? Its time entries go back to Unbilled.")
                                      : t("Remove this line?"),
                                action: () => api.del(`${base}/lines/${line.id}`),
                                done: t("Line deleted"),
                              })
                            }
                          >
                            {t("Delete")}
                          </Button>
                        </Row>
                      </td>
                    )}
                  </tr>
                ))}
                {bill.other_lines.map((line) => {
                  const item = line.kind === "goods" ? bill.goods.find((g) => g.id === line.id) : undefined;
                  return (
                    <tr key={`${line.kind}-${line.id}`}>
                      <td data-label={t("Description")} data-raw="">{line.description}</td>
                      <td data-label={t("Quantity")} className="end"><Num value={line.quantity} /></td>
                      <td data-label={t("Unit price")} className="end">{rate(line.unit_price)}</td>
                      <td data-label={t("Amount")} className="end">{money(line.total_amount)}</td>
                      {draft && (
                        <td data-label={t("Actions")}>
                          <Row>
                            {item && <Button small onClick={() => setEditGood(item)}>{t("Edit")}</Button>}
                            <Button
                              small
                              onClick={() =>
                                setDeleting({
                                  title: t("Take off the invoice"),
                                  lost:
                                    line.kind === "expense"
                                      ? t("The expense is taken off this invoice and can be billed again.")
                                      : t("The good is taken off this invoice."),
                                  action: () => api.del(`${base}/${line.kind === "expense" ? "expenses" : "goods"}/${line.id}`),
                                  done: t("Taken off the invoice"),
                                })
                              }
                            >
                              {t("Take off")}
                            </Button>
                          </Row>
                        </td>
                      )}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
          {bill.costs.length > 0 && (
            <Stack>
              <h3>{t("Project costs on this bill")}</h3>
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Date")}</th>
                    <th scope="col">{t("Description")}</th>
                    <th scope="col" className="end">{t("Amount")}</th>
                    <th scope="col">{t("Supplier's bill")}</th>
                  </tr>
                </thead>
                <tbody>
                  {bill.costs.map((cost) => (
                    <tr key={cost.id}>
                      <td data-label={t("Date")}><DateText value={cost.cost_date} /></td>
                      <td data-label={t("Description")}>
                        <span data-raw="">{cost.description}</span>
                        {cost.recurring_cost_id !== null && <span className="muted"> · {t("Repeats every month")}</span>}
                      </td>
                      <td data-label={t("Amount")} className="end">{money(cost.amount, cost.currency_code)}</td>
                      <td data-label={t("Supplier's bill")}>
                        <Row>
                          {sees.prices && cost.receipt_path && <a href={`${base}/costs/${cost.id}/bill`} target="_blank" rel="noreferrer">{t("View")}</a>}
                          {draft && <Button small onClick={() => setBillFor(cost.id)}>{cost.receipt_path ? t("Replace") : t("Add bill")}</Button>}
                          {draft && cost.invoice_item_id === null && <Button small onClick={() => setLinkCost(cost.id)}>{t("Link")}</Button>}
                        </Row>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Stack>
          )}
          {bill.expenses.length > 0 && (
            <Stack>
              <h3>{t("Expenses on this bill")}</h3>
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Date")}</th>
                    <th scope="col">{t("Title")}</th>
                    <th scope="col" className="end">{t("Amount")}</th>
                    <th scope="col">{t("Receipt")}</th>
                  </tr>
                </thead>
                <tbody>
                  {bill.expenses.map((expense) => (
                    <tr key={expense.id}>
                      <td data-label={t("Date")}><DateText value={expense.expense_date} /></td>
                      <td data-label={t("Title")}>
                        <span data-raw="">{expense.title}</span>
                        {expense.status === "pending" && <span className="muted"> · {t("Waiting for approval")}</span>}
                      </td>
                      <td data-label={t("Amount")} className="end">{money(expense.amount, expense.currency_code)}</td>
                      <td data-label={t("Receipt")}>
                        <Row>
                          {sees.prices && expense.receipt_path && <a href={`${base}/expenses/${expense.id}/receipt`} target="_blank" rel="noreferrer">{t("View")}</a>}
                          {draft && <Button small onClick={() => setReceiptFor(expense.id)}>{expense.receipt_path ? t("Replace") : t("Add receipt")}</Button>}
                          {expense.status === "pending" && (
                            <Button small onClick={() => run(() => api.post(`/api/v1/invoices/expenses/${expense.id}/approve`, {}), t("Expense approved"))}>{t("Approve")}</Button>
                          )}
                        </Row>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Stack>
          )}
          {draft && missingRows.length > 0 && (
            <Stack>
              <h3>{t("Not logged yet")}</h3>
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Description")}</th>
                    <th scope="col">{t("Category")}</th>
                    <th scope="col" className="end">{t("Last amount")}</th>
                    <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                  </tr>
                </thead>
                <tbody>
                  {missingRows.map((row) => (
                    <tr key={row.key}>
                      <td data-label={t("Description")} data-raw="">{row.description}</td>
                      <td data-label={t("Category")} data-raw="">{row.category_name || row.category}</td>
                      <td data-label={t("Last amount")} className="end">{money(row.last_amount, row.currency_code)}</td>
                      <td data-label={t("Actions")}>
                        <Row>
                          <Button small onClick={() => setMissing(row)}>{t("Log and add")}</Button>
                          {row.recurring_cost_id === null && <Button small onClick={() => setRecurring(row)}>{t("Make it recurring")}</Button>}
                        </Row>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Stack>
          )}
        </Stack>
      </Card>

      <Dialog title={edit === "new" ? t("Add line") : t("Edit line")} open={edit !== null} onClose={() => setEdit(null)}>
        {edit !== null && <Form fields={lineFields(stockChoices, edit === "new" ? "manual" : edit.kind)} values={edit === "new" ? { quantity: 1, tax2_applies: true } : { ...edit, stock_item_id: edit.stock_item_id === null ? "" : String(edit.stock_item_id), warehouse_id: edit.warehouse_id === null ? "" : String(edit.warehouse_id) }} onSubmit={save} onCancel={() => setEdit(null)} noGuard />}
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
      <Dialog title={t("Edit good")} open={editGood !== null} onClose={() => setEditGood(null)}>
        {editGood && (
          <Form
            fields={[
              { name: "name", label: t("Name"), type: "text", required: true },
              { name: "description", label: t("Description"), type: "textarea" },
              { name: "category", label: t("Category"), type: "choice", required: true, options: [
                { value: "product", label: t("Product") }, { value: "service", label: t("Service") },
                { value: "material", label: t("Material") }, { value: "license", label: t("License") },
                { value: "other", label: t("Other") },
              ] },
              { name: "quantity", label: t("Quantity"), type: "number", required: true },
              { name: "unit_price", label: t("Unit price"), type: "number", required: true },
              { name: "sku", label: t("SKU"), type: "text" },
              { name: "billable", label: t("Billable"), type: "switch" },
            ]}
            values={{ name: editGood.name, description: editGood.description, category: editGood.category, quantity: editGood.quantity, unit_price: editGood.unit_price, sku: editGood.sku, billable: editGood.billable }}
            onCancel={() => setEditGood(null)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/goods/${editGood.id}`, values);
              setEditGood(null);
              await run(async () => undefined, t("Good saved"));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Log a cost")} open={logCost} onClose={() => setLogCost(false)}>
        {logCost && (
          <Form
            fields={[
              { name: "project_id", label: t("Project"), type: "choice", required: true, options: projectOptions },
              { name: "description", label: t("Description"), type: "text", required: true },
              ...(categoryOptions.length
                ? ([{ name: "category_id", label: t("Category"), type: "choice", required: true, options: categoryOptions }] as Field[])
                : ([{ name: "category", label: t("Category"), type: "text", required: true }] as Field[])),
              { name: "amount", label: t("Amount"), type: "money", required: true, currency: bill.currency_code },
              { name: "cost_date", label: t("Date"), type: "date", required: true },
              { name: "notes", label: t("Notes"), type: "textarea" },
              { name: "repeat", label: t("Repeat"), type: "choice", options: [
                { value: "once", label: t("Once") },
                { value: "monthly", label: t("Every month with the same amount") },
                { value: "monthly_ask", label: t("Every month, asking for the amount") },
              ] },
              { name: "receipt_file", label: t("Supplier's bill"), type: "file", accept: ".png,.jpg,.jpeg,.gif,.pdf" },
            ]}
            values={{ repeat: "once", cost_date: bill.issue_date }}
            submitLabel={t("Log and add to the invoice")}
            onCancel={() => setLogCost(false)}
            noGuard
            onSubmit={async (values) => {
              const body = { ...values, repeat: values.repeat || "once" };
              await api.post(`${base}/costs`, toFormData(body));
              setLogCost(false);
              await run(async () => undefined, t("Cost logged and added to the invoice."));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Log an expense")} open={logExpense} onClose={() => setLogExpense(false)}>
        {logExpense && (
          <Form
            fields={[
              { name: "title", label: t("Title"), type: "text", required: true },
              { name: "category", label: t("Category"), type: "text", required: true },
              { name: "amount", label: t("Amount"), type: "money", required: true, currency: bill.currency_code },
              { name: "expense_date", label: t("Date"), type: "date", required: true },
              { name: "project_id", label: t("Project"), type: "choice", options: projectOptions },
              { name: "notes", label: t("Notes"), type: "textarea" },
              { name: "reimbursable", label: t("Reimbursable"), type: "switch" },
              { name: "receipt_file", label: t("Receipt"), type: "file", accept: ".png,.jpg,.jpeg,.gif,.pdf" },
            ]}
            values={{ expense_date: bill.issue_date }}
            submitLabel={t("Log and add to the invoice")}
            onCancel={() => setLogExpense(false)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/expenses`, toFormData(values));
              setLogExpense(false);
              await run(async () => undefined, t("Expense logged and added to the invoice."));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Supplier's bill")} open={billFor !== null} onClose={() => setBillFor(null)}>
        {billFor !== null && (
          <Form
            fields={[{ name: "receipt_file", label: t("File"), type: "file", required: true, accept: ".png,.jpg,.jpeg,.gif,.pdf" }]}
            submitLabel={t("Save")}
            onCancel={() => setBillFor(null)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/costs/${billFor}/bill`, toFormData(values));
              setBillFor(null);
              await run(async () => undefined, t("Bill saved."));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Link the cost to a line")} open={linkCost !== null} onClose={() => setLinkCost(null)}>
        {linkCost !== null && (
          <Form
            fields={[{
              name: "line_id", label: t("Line"), type: "choice", required: true,
              options: bill.items.filter((x) => x.kind === "manual" || x.kind === "cost").map((x) => ({ value: String(x.id), label: x.description })),
            }]}
            submitLabel={t("Link")}
            onCancel={() => setLinkCost(null)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/costs/link`, { links: [{ cost_id: linkCost, line_id: Number(values.line_id) }] });
              setLinkCost(null);
              await run(async () => undefined, t("Costs linked to their lines."));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Receipt")} open={receiptFor !== null} onClose={() => setReceiptFor(null)}>
        {receiptFor !== null && (
          <Form
            fields={[{ name: "receipt_file", label: t("File"), type: "file", required: true, accept: ".png,.jpg,.jpeg,.gif,.pdf" }]}
            submitLabel={t("Save")}
            onCancel={() => setReceiptFor(null)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/expenses/${receiptFor}/receipt`, toFormData(values));
              setReceiptFor(null);
              await run(async () => undefined, t("Receipt saved."));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Log and add to the invoice")} open={missing !== null} onClose={() => setMissing(null)}>
        {missing && (
          <Stack>
            <p data-raw="">{missing.description}</p>
            <Form
              fields={[
                { name: "amount", label: t("Amount"), type: "money", required: true, currency: bill.currency_code },
                { name: "receipt_file", label: t("Supplier's bill"), type: "file", accept: ".png,.jpg,.jpeg,.gif,.pdf" },
              ]}
              values={{ amount: missing.last_amount }}
              submitLabel={t("Log and add to the invoice")}
              onCancel={() => setMissing(null)}
              noGuard
              onSubmit={async (values) => {
                await api.post(`${base}/costs/not-logged`, toFormData({
                  ...values,
                  project_id: missing.project_id,
                  description: missing.description,
                  category_id: missing.category_id,
                  category: missing.category,
                  recurring_cost_id: missing.recurring_cost_id,
                }));
                setMissing(null);
                await run(async () => undefined, t("Cost logged and added to the invoice."));
              }}
            />
          </Stack>
        )}
      </Dialog>
      <Dialog title={t("Make it recurring")} open={recurring !== null} onClose={() => setRecurring(null)}>
        {recurring && (
          <Stack>
            <p>{t("It repeats every month from the next period. Log this period's cost with Log and add.")}</p>
            <Form
              fields={[{ name: "amount", label: t("Amount"), type: "money", required: true, currency: bill.currency_code }]}
              values={{ amount: recurring.last_amount }}
              submitLabel={t("Make it recurring")}
              onCancel={() => setRecurring(null)}
              noGuard
              onSubmit={async (values) => {
                await api.post(`${base}/costs/not-logged/recurring`, {
                  ...values,
                  project_id: recurring.project_id,
                  description: recurring.description,
                  category_id: recurring.category_id,
                  category: recurring.category,
                  recurring_cost_id: recurring.recurring_cost_id,
                });
                setRecurring(null);
                await run(async () => undefined, t("It now repeats every month from the next period."));
              }}
            />
          </Stack>
        )}
      </Dialog>
      <Dialog title={t("Add unbilled work")} open={adding} onClose={() => setAdding(false)} wide>
        {adding && <AddWork base={base} currency={bill.currency_code} close={() => setAdding(false)} run={run} />}
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={deleting?.title ?? ""}
        lost={deleting?.lost ?? ""}
        onClose={() => setDeleting(null)}
        onDelete={async () => {
          if (!deleting) return;
          await deleting.action();
          const done = deleting.done;
          setDeleting(null);
          await run(async () => undefined, done);
        }}
      />
    </>
  );
}

function AddWork({ base, currency, close, run }: { base: string; currency: string; close: () => void; run: ReturnType<typeof useAct>["run"] }) {
  const found = useQuery({ queryKey: ["invoices", "addable", base], queryFn: () => api.get<Addable>(`${base}/addable`), enabled: true });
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
