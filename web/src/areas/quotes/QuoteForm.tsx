import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, Button, Card, Dialog, Facts, Form, Grid, Money, Num, Row, Stack, t, useToast,
  type Field, type Values,
} from "../../kit";
import { discountTypes, expenseCategories, goodCategories, quotesApi } from "./parts.tsx";
import type { ItemInput, Quote } from "./types/index.ts";

export type LineKind = "item" | "expense" | "good";

export interface LineDraft {
  [key: string]: unknown;
  key: number;
  id?: number;
  line_kind: LineKind;
  description: string;
  display_name: string;
  category: string;
  line_date: string;
  sku: string;
  quantity: string;
  unit_price: string;
  unit: string;
  line_source: "manual" | "stock";
  stock_item_id: number | null;
  warehouse_id: number | null;
}

interface StockChoices {
  items: { id: number; sku: string; name: string; default_price: number | null; unit: string; description: string | null }[];
  warehouses: { id: number; code: string; name: string }[];
}

const draftFromItem = (item: Quote["items"][number], key: number): LineDraft => ({
  key,
  id: item.id,
  line_kind: (item.line_kind as LineKind) ?? "item",
  description: item.description === "-" ? "" : item.description,
  display_name: item.display_name ?? "",
  category: item.category ?? "",
  line_date: item.line_date ?? "",
  sku: item.sku ?? "",
  quantity: String(item.quantity),
  unit_price: String(item.unit_price),
  unit: item.unit ?? "",
  line_source: item.stock_item_id ? "stock" : "manual",
  stock_item_id: item.stock_item_id,
  warehouse_id: item.warehouse_id,
});

const emptyLine = (kind: LineKind, key: number): LineDraft => ({
  key,
  line_kind: kind,
  description: "",
  display_name: "",
  category: kind === "expense" ? "other" : kind === "good" ? "product" : "",
  line_date: "",
  sku: "",
  quantity: "1",
  unit_price: "0",
  unit: "",
  line_source: "manual",
  stock_item_id: null,
  warehouse_id: null,
});

function lineText(line: LineDraft): string {
  const display = line.display_name.trim();
  const description = line.description.trim();
  const parts: string[] = [];
  if (display) {
    parts.push(display);
    if (description && description !== display) parts.push(description);
  } else {
    parts.push(description || "-");
  }
  let text = parts.join(" — ");
  if (line.line_kind === "expense" && line.category) text += ` (${line.category})`;
  if (line.line_kind === "good" && line.sku) text += ` [${line.sku}]`;
  return text;
}

function linePayload(line: LineDraft): ItemInput {
  return {
    id: line.id ?? null,
    description: line.description.trim() || null,
    display_name: line.line_kind === "item" ? null : line.display_name.trim() || null,
    category: line.line_kind === "item" ? null : line.category.trim() || null,
    line_date: line.line_kind === "expense" && line.line_date ? line.line_date : null,
    sku: line.line_kind === "good" ? line.sku.trim() || null : null,
    quantity: Number(line.quantity) || 1,
    unit_price: Number(line.unit_price) || 0,
    unit: line.line_kind === "item" ? line.unit.trim() || null : null,
    line_kind: line.line_kind,
    stock_item_id: line.line_kind === "item" && line.line_source === "stock" ? line.stock_item_id : null,
    warehouse_id: line.line_kind === "item" && line.line_source === "stock" ? line.warehouse_id : null,
    position: null,
  };
}

export function QuoteForm({ mode, quote }: { mode: "create" | "edit"; quote?: Quote }) {
  const toast = useToast();
  const navigate = useNavigate();
  const nextKey = useRef(1);
  const key = () => nextKey.current++;
  const [lines, setLines] = useState<LineDraft[]>(() => (quote ? quote.items.map((item) => draftFromItem(item, key())) : [emptyLine("item", key())]));
  const [editing, setEditing] = useState<{ kind: LineKind; index: number | null } | null>(null);

  const clients = useQuery({
    queryKey: ["quotes", "clients"],
    queryFn: () => api.get<{ clients: { id: number; name: string }[] }>("/api/v1/clients/options"),
  });
  const stock = useQuery({
    queryKey: ["quotes", "inventory-choices"],
    queryFn: () => api.get<StockChoices>("/api/v1/inventory/choices"),
    retry: false,
  });

  const clientOptions = (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name }));
  const stockItems = stock.data?.items ?? [];
  const warehouses = stock.data?.warehouses ?? [];

  const headerFields = (): Field[] => [
    ...(mode === "create"
      ? ([{ name: "client_id", label: t("Client"), type: "choice", required: true, options: clientOptions }] as Field[])
      : []),
    { name: "title", label: t("Title"), type: "text", required: true, placeholder: t("Quote title") },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Quote description") },
    { name: "tax_rate", label: t("Tax Rate (%)"), type: "number" },
    { name: "currency_code", label: t("Currency"), type: "text", maxLength: 3 },
    { name: "valid_until", label: t("Valid Until"), type: "date" },
    { name: "payment_terms", label: t("Payment Terms"), type: "text", placeholder: t("e.g., Net 30") },
    { name: "discount_type", label: t("Discount Type"), type: "choice", options: discountTypes() },
    { name: "discount_amount", label: t("Discount Amount"), type: "number", placeholder: t("0.00") },
    { name: "discount_reason", label: t("Discount Reason"), type: "text", placeholder: t("Reason for discount") },
    { name: "coupon_code", label: t("Coupon Code"), type: "text", placeholder: t("Optional coupon code") },
    ...(mode === "create"
      ? ([{ name: "requires_approval", label: t("Requires approval before sending"), type: "switch" }] as Field[])
      : ([{ name: "visible_to_client", label: t("Visible to client"), type: "switch" }] as Field[])),
    { name: "notes", label: t("Internal Notes"), type: "textarea", placeholder: t("Internal notes (not visible to client)") },
    { name: "terms", label: t("Terms and Conditions"), type: "textarea", placeholder: t("Terms and conditions") },
  ];

  const lineFields = (kind: LineKind): Field[] => {
    if (kind === "expense") {
      return [
        { name: "display_name", label: t("Title"), type: "text", placeholder: t("Title") },
        { name: "description", label: t("Description"), type: "text", placeholder: t("Description") },
        { name: "category", label: t("Category"), type: "choice", options: expenseCategories() },
        { name: "unit_price", label: t("Amount"), type: "number", required: true, placeholder: t("0.00") },
        { name: "line_date", label: t("Date"), type: "date" },
      ];
    }
    if (kind === "good") {
      return [
        { name: "display_name", label: t("Name"), type: "text", placeholder: t("Name") },
        { name: "description", label: t("Description"), type: "text", placeholder: t("Description") },
        { name: "category", label: t("Category"), type: "choice", options: goodCategories() },
        { name: "quantity", label: t("Qty"), type: "number", required: true },
        { name: "unit_price", label: t("Price"), type: "number", required: true },
        { name: "sku", label: t("SKU"), type: "text", placeholder: t("SKU") },
      ];
    }
    return [
      {
        name: "line_source",
        label: t("Line type"),
        type: "choice",
        options: [
          { value: "manual", label: t("Manual entry") },
          { value: "stock", label: t("From stock") },
        ],
      },
      {
        name: "stock_item_id",
        label: t("Stock"),
        type: "choice",
        options: stockItems.map((item) => ({ value: String(item.id), label: `${item.sku} - ${item.name}` })),
        showIf: (values) => values.line_source === "stock",
      },
      {
        name: "warehouse_id",
        label: t("Warehouse"),
        type: "choice",
        options: warehouses.map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` })),
        showIf: (values) => values.line_source === "stock",
      },
      { name: "description", label: t("Description"), type: "text", placeholder: t("Item description") },
      { name: "quantity", label: t("Qty"), type: "number", required: true },
      { name: "unit", label: t("Unit"), type: "text", placeholder: t("Unit") },
      { name: "unit_price", label: t("Price"), type: "number", required: true },
    ];
  };

  const valuesForDialog = (line: LineDraft): Values => ({
    ...line,
    stock_item_id: line.stock_item_id === null ? "" : String(line.stock_item_id),
    warehouse_id: line.warehouse_id === null ? "" : String(line.warehouse_id),
  });

  const saveLine = (values: Values) => {
    if (!editing) return;
    const kind = editing.kind;
    const num = (value: unknown) => (value === null || value === undefined ? "" : String(value));
    const next: LineDraft = {
      key: editing.index === null ? key() : lines[editing.index]?.key ?? key(),
      id: editing.index === null ? undefined : lines[editing.index]?.id,
      line_kind: kind,
      description: String(values.description ?? ""),
      display_name: String(values.display_name ?? ""),
      category: kind === "item" ? "" : String(values.category ?? ""),
      line_date: kind === "expense" ? String(values.line_date ?? "") : "",
      sku: kind === "good" ? String(values.sku ?? "") : "",
      quantity: num(values.quantity) || "1",
      unit_price: num(values.unit_price) || "0",
      unit: kind === "item" ? String(values.unit ?? "") : "",
      line_source: kind === "item" && values.line_source === "stock" ? "stock" : "manual",
      stock_item_id: kind === "item" && values.stock_item_id ? Number(values.stock_item_id) : null,
      warehouse_id: kind === "item" && values.warehouse_id ? Number(values.warehouse_id) : null,
    };
    setLines((old) => (editing.index === null ? [...old, next] : old.map((line, i) => (i === editing.index ? next : line))));
    setEditing(null);
  };

  const move = (index: number, delta: number) => {
    setLines((old) => {
      const target = index + delta;
      if (target < 0 || target >= old.length) return old;
      const copy = [...old];
      const [row] = copy.splice(index, 1);
      if (row) copy.splice(target, 0, row);
      return copy;
    });
  };

  const remove = (index: number) => setLines((old) => old.filter((_, i) => i !== index));

  const save = async (values: Values) => {
    const items = lines.map(linePayload);
    if (mode === "create") {
      const body = {
        ...values,
        client_id: values.client_id ? Number(values.client_id) : null,
        requires_approval: Boolean(values.requires_approval),
        items,
      };
      const reply = await api.post<{ quote: Quote }>(quotesApi, body);
      toast(t("Quote created successfully"));
      await navigate(`/quotes/${reply.quote.id}`);
    } else if (quote) {
      const body = { ...values, visible_to_client: Boolean(values.visible_to_client), items };
      await api.post<{ quote: Quote }>(`${quotesApi}/${quote.id}/edit`, body);
      toast(t("Quote updated successfully"));
      await navigate(`/quotes/${quote.id}`);
    }
  };

  const section = (kind: LineKind, title: string, subtitle: string, action: string) => {
    const rows = lines.map((line, index) => ({ line, index })).filter(({ line }) => line.line_kind === kind);
    return (
      <Card
        title={title}
        actions={<Button small onClick={() => setEditing({ kind, index: null })}>{action}</Button>}
      >
        <Stack>
          <p className="muted">{subtitle}</p>
          {rows.length === 0 && <p className="muted">{t("No lines yet. Add the first one.")}</p>}
          {rows.length > 0 && (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Description")}</th>
                    <th scope="col" className="end">{t("Qty")}</th>
                    <th scope="col" className="end">{t("Price")}</th>
                    <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map(({ line, index }, position) => (
                    <tr key={line.key}>
                      <td data-label={t("Description")}>
                        <span data-raw="">{lineText(line)}</span>
                        {line.line_source === "stock" && line.stock_item_id !== null && (
                          <span className="muted"> · {t("From stock")}</span>
                        )}
                      </td>
                      <td data-label={t("Qty")} className="end"><Num value={line.quantity || "0"} /></td>
                      <td data-label={t("Price")} className="end"><Money value={Number(line.unit_price) || 0} currency={mode === "edit" ? quote?.currency_code : undefined} rate /></td>
                      <td data-label={t("Actions")}>
                        <Row>
                          <Button small disabled={position === 0} title={position === 0 ? t("This is the first line") : undefined} onClick={() => move(index, -1)}>{t("Move up")}</Button>
                          <Button small disabled={position === rows.length - 1} title={position === rows.length - 1 ? t("This is the last line") : undefined} onClick={() => move(index, 1)}>{t("Move down")}</Button>
                          <Button small onClick={() => setEditing({ kind, index })}>{t("Edit")}</Button>
                          <Button small variant="danger" onClick={() => remove(index)}>{t("Remove")}</Button>
                        </Row>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Stack>
      </Card>
    );
  };

  const initial: Values = quote
    ? {
        title: quote.title,
        description: quote.description ?? "",
        tax_rate: quote.tax_rate,
        currency_code: quote.currency_code,
        valid_until: quote.valid_until ?? "",
        payment_terms: quote.payment_terms ?? "",
        discount_type: quote.discount_type ?? "",
        discount_amount: quote.discount_amount || "",
        discount_reason: quote.discount_reason ?? "",
        coupon_code: quote.coupon_code ?? "",
        visible_to_client: quote.visible_to_client,
        notes: quote.notes ?? "",
        terms: quote.terms ?? "",
      }
    : {
        title: "",
        description: "",
        tax_rate: 0,
        currency_code: "EUR",
        valid_until: "",
        payment_terms: "",
        discount_type: "",
        discount_amount: "",
        discount_reason: "",
        coupon_code: "",
        requires_approval: false,
        notes: "",
        terms: "",
      };

  return (
    <Stack gap="large">
      {mode === "edit" && quote && (
        <Card title={t("Client")}>
          <Facts items={[[t("Client"), <span key="client" data-raw="">{quote.client_name}</span>]]} />
          <p className="muted">{t("Client cannot be changed")}</p>
        </Card>
      )}
      <Form
        fields={headerFields()}
        values={initial}
        submitLabel={mode === "create" ? t("Create Quote") : t("Update Quote")}
        cancelLabel={t("Cancel")}
        onCancel={() => void navigate(mode === "create" ? "/quotes" : `/quotes/${quote?.id ?? ""}`)}
        onSubmit={save}
      >
        <Grid min={22}>
          {section("item", t("Quote line items"), t("Services, labor, and catalog lines"), t("Add line"))}
          {section("expense", t("Costs"), t("One-off costs (e.g. travel, materials)"), t("Add cost"))}
          {section("good", t("Extra goods"), t("Products, licenses, hardware"), t("Add good"))}
        </Grid>
      </Form>
      <Dialog
        title={editing ? (editing.index === null ? t("Add line") : t("Edit line")) : ""}
        open={editing !== null}
        onClose={() => setEditing(null)}
        wide
      >
        {editing && (
          <Form
            fields={lineFields(editing.kind)}
            values={editing.index === null ? emptyLine(editing.kind, 0) : valuesForDialog(lines[editing.index] ?? emptyLine(editing.kind, 0))}
            submitLabel={t("Save line")}
            onCancel={() => setEditing(null)}
            onSubmit={saveLine}
            noGuard
          />
        )}
      </Dialog>
    </Stack>
  );
}
