import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams, useSearchParams } from "react-router";
import { api, Button, Card, Form, Loading, PageHead, Stack, t, today, useSettings, useToast, type Field, type Values } from "../../kit";
import { Name, currencyChoices, itemsApi, ordersApi, useChoices } from "./parts.tsx";
import type { ItemDetail, PurchaseOrder } from "./types/index.ts";

interface Row {
  key: number;
  id: number | null;
  stock_item_id: string;
  supplier_stock_item_id: number | null;
  description: string;
  quantity_ordered: string;
  unit_cost: string;
  warehouse_id: string;
  supplier_sku: string;
}

let nextKey = 1;

function blankRow(): Row {
  return { key: nextKey++, id: null, stock_item_id: "", supplier_stock_item_id: null, description: "", quantity_ordered: "1", unit_cost: "", warehouse_id: "", supplier_sku: "" };
}

interface Initial {
  order?: PurchaseOrder;
  rows: Row[];
  supplierId: string;
}

function OrderForm({ editing, orderId, initial }: { editing: boolean; orderId: string | undefined; initial: Initial }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const choices = useChoices();
  const [rows, setRows] = useState<Row[]>(initial.rows);
  const [supplierId, setSupplierId] = useState<string>(initial.supplierId);
  const order = initial.order;

  const items = (choices.data?.items ?? []).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  const projects = (choices.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name }));
  const currencies = currencyChoices(order?.currency_code ?? "EUR")
    .concat((choices.data?.currencies ?? []).filter((c) => !["EUR", "USD", "GBP", "CHF"].includes(c)).map((c) => ({ value: c, label: c })));

  const fields: Field[] = [
    ...(!editing
      ? ([
          {
            name: "supplier_id",
            label: t("Supplier"),
            type: "choice",
            required: true,
            options: (choices.data?.suppliers ?? []).map((s) => ({ value: String(s.id), label: `${s.code} - ${s.name}` })),
            placeholder: t("Select Supplier"),
          },
        ] as Field[])
      : []),
    { name: "order_date", label: t("Order Date"), type: "date", required: true },
    { name: "expected_delivery_date", label: t("Expected Delivery Date"), type: "date" },
    { name: "project_id", label: t("Project"), type: "choice", options: projects, placeholder: t("No project") },
    { name: "currency_code", label: t("Currency"), type: "choice", required: true, options: currencies },
    { name: "notes", label: t("Notes"), type: "textarea", placeholder: t("Notes visible to supplier") },
    { name: "internal_notes", label: t("Internal Notes"), type: "textarea", placeholder: t("Internal notes (not visible to supplier)") },
  ];

  const setRow = (key: number, change: Partial<Row>) => setRows((old) => old.map((r) => (r.key === key ? { ...r, ...change } : r)));
  const pickItem = (key: number, value: string) => {
    const item = (choices.data?.items ?? []).find((i) => String(i.id) === value);
    const row = rows.find((r) => r.key === key);
    setRow(key, {
      stock_item_id: value,
      description: row?.description ? row.description : (item?.name ?? ""),
      unit_cost: row?.unit_cost ? row.unit_cost : item?.default_cost === null || item?.default_cost === undefined ? "" : String(item.default_cost),
    });
  };

  const onSubmit = async (values: Values) => {
    const body: Values = {
      order_date: values.order_date,
      expected_delivery_date: values.expected_delivery_date || null,
      project_id: values.project_id ? Number(values.project_id) : null,
      currency_code: values.currency_code,
      notes: values.notes || null,
      internal_notes: values.internal_notes || null,
      items: rows.map((r) => ({
        id: r.id,
        stock_item_id: r.stock_item_id ? Number(r.stock_item_id) : null,
        supplier_stock_item_id: r.supplier_stock_item_id,
        description: r.description,
        quantity_ordered: r.quantity_ordered || "1",
        unit_cost: r.unit_cost === "" ? null : r.unit_cost,
        warehouse_id: r.warehouse_id ? Number(r.warehouse_id) : null,
        supplier_sku: r.supplier_sku || null,
      })),
    };
    if (!editing) body.supplier_id = Number(supplierId);
    const reply = editing
      ? await api.put<{ purchase_order: { id: number } }>(`${ordersApi}/${orderId}`, body)
      : await api.post<{ purchase_order: { id: number } }>(ordersApi, body);
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(editing ? t("Purchase order updated successfully.") : t("Purchase order created successfully."));
    await navigate(`/inventory/purchase-orders/${reply.purchase_order.id}`);
  };

  return (
    <>
      <PageHead
        title={editing ? t("Edit Purchase Order") : t("New Purchase Order")}
        sub={editing ? t("Update purchase order details") : t("Create a new purchase order to a supplier")}
        back={{ to: editing ? `/inventory/purchase-orders/${orderId}` : "/inventory/purchase-orders", label: t("Purchase Orders") }}
      />
      {editing && order && (
        <p className="muted">
          {t("Supplier")}: <Name>{order.supplier_name}</Name> · {t("PO Number")}: <Name>{order.po_number}</Name>
        </p>
      )}
      <Card>
        <Form
          fields={fields}
          values={
            order
              ? { ...order }
              : { order_date: today(settings.timezone), currency_code: "EUR", supplier_id: initial.supplierId || undefined }
          }
          submitLabel={editing ? t("Update Purchase Order") : t("Create Purchase Order")}
          onCancel={() => void navigate(editing ? `/inventory/purchase-orders/${orderId}` : "/inventory/purchase-orders")}
          onChange={(next) => {
            if (!editing && next.supplier_id) setSupplierId(String(next.supplier_id));
          }}
          onSubmit={onSubmit}
        >
          <div className="field">
            <strong>{t("Items")}</strong>
            <Stack gap="small">
              {rows.map((row) => (
                <div className="row" key={row.key}>
                  <label className="field">
                    <span>{t("Stock Item")}</span>
                    <select value={row.stock_item_id} onChange={(e) => pickItem(row.key, e.target.value)}>
                      <option value="">{t("Select Item")}</option>
                      {items.map((o) => (
                        <option key={o.value} value={o.value}>{o.label}</option>
                      ))}
                    </select>
                  </label>
                  <label className="field">
                    <span>{t("Description")}</span>
                    <input required value={row.description} onChange={(e) => setRow(row.key, { description: e.target.value })} />
                  </label>
                  <label className="field">
                    <span>{t("Qty")}</span>
                    <input className="num-input" inputMode="decimal" required value={row.quantity_ordered} onChange={(e) => setRow(row.key, { quantity_ordered: e.target.value })} />
                  </label>
                  <label className="field">
                    <span>{t("Unit Cost")}</span>
                    <input className="num-input" inputMode="decimal" required={row.id === null} value={row.unit_cost} onChange={(e) => setRow(row.key, { unit_cost: e.target.value })} />
                  </label>
                  <label className="field">
                    <span>{t("Warehouse")}</span>
                    <select value={row.warehouse_id} onChange={(e) => setRow(row.key, { warehouse_id: e.target.value })}>
                      <option value="">{t("Select Warehouse")}</option>
                      {warehouses.map((o) => (
                        <option key={o.value} value={o.value}>{o.label}</option>
                      ))}
                    </select>
                  </label>
                  <label className="field">
                    <span>{t("Supplier SKU")}</span>
                    <input value={row.supplier_sku} onChange={(e) => setRow(row.key, { supplier_sku: e.target.value })} />
                  </label>
                  <Button small variant="danger" onClick={() => setRows((old) => old.filter((r) => r.key !== row.key))}>
                    {t("Remove")}
                  </Button>
                </div>
              ))}
            </Stack>
            <div className="row">
              <Button small onClick={() => setRows((old) => [...old, blankRow()])}>{t("Add Item")}</Button>
            </div>
          </div>
        </Form>
      </Card>
    </>
  );
}

export default function PurchaseOrderFormPage() {
  const params = useParams();
  const editing = params.id !== undefined;
  const [search] = useSearchParams();
  const choices = useChoices();
  const preItemId = !editing ? search.get("stock_item_id") : null;
  const detail = useQuery({
    queryKey: ["stock", "order", params.id],
    queryFn: () => api.get<{ purchase_order: PurchaseOrder }>(`${ordersApi}/${params.id}`),
    enabled: editing,
  });
  const prefill = useQuery({
    queryKey: ["stock", "item", preItemId],
    queryFn: () => api.get<ItemDetail>(`${itemsApi}/${preItemId}`),
    enabled: Boolean(preItemId),
  });
  if (choices.isPending) return <Loading />;
  if (editing) {
    if (detail.isPending) return <Loading />;
    if (detail.error || !detail.data) return <Card><p>{t("This purchase order was not found.")}</p></Card>;
    const order = detail.data.purchase_order;
    const rows: Row[] = order.items.map((item) => ({
      key: nextKey++,
      id: item.id,
      stock_item_id: item.stock_item_id === null ? "" : String(item.stock_item_id),
      supplier_stock_item_id: item.supplier_stock_item_id,
      description: item.description,
      quantity_ordered: String(item.quantity_ordered),
      unit_cost: item.unit_cost === null ? "" : String(item.unit_cost),
      warehouse_id: item.warehouse_id === null ? "" : String(item.warehouse_id),
      supplier_sku: item.supplier_sku ?? "",
    }));
    return <OrderForm editing orderId={order.id === undefined ? params.id : String(order.id)} initial={{ order, rows, supplierId: String(order.supplier_id) }} />;
  }
  if (preItemId && prefill.isPending) return <Loading />;
  let rows: Row[] = [blankRow()];
  let supplierId = search.get("supplier_id") ?? "";
  if (preItemId && prefill.data) {
    const detail = prefill.data;
    const link = detail.suppliers.find((s) => s.is_preferred) ?? detail.suppliers[0];
    const quantity = search.get("quantity");
    rows = [
      {
        key: nextKey++,
        id: null,
        stock_item_id: String(detail.item.id),
        supplier_stock_item_id: link?.id ?? null,
        description: detail.item.name,
        quantity_ordered: quantity && Number(quantity) > 0 ? quantity : String(detail.item.reorder_quantity ?? 1),
        unit_cost: String(link?.unit_cost ?? detail.item.default_cost ?? 0),
        warehouse_id: search.get("warehouse_id") ?? "",
        supplier_sku: link?.supplier_sku ?? "",
      },
    ];
    if (!supplierId && link) supplierId = String(link.supplier_id);
  }
  return <OrderForm editing={false} orderId={undefined} initial={{ rows, supplierId }} />;
}
