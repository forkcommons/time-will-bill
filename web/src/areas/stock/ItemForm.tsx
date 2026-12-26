import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, Form, LinkButton, Loading, PageHead, Row, Stack, t, useToast, type Field, type Values } from "../../kit";
import { ItemFormFields } from "./itemFields.ts";
import { currencyChoices, itemsApi, suppliersApi, useChoices } from "./parts.tsx";
import type { ItemDetail } from "./types/index.ts";

interface LinkRow {
  key: number;
  id?: number;
  supplier_id: string;
  supplier_sku: string;
  unit_cost: string;
  minimum_order_quantity: string;
  lead_time_days: string;
  is_preferred: boolean;
}

let nextKey = 1;

export default function ItemFormPage() {
  const params = useParams();
  const editing = params.id !== undefined;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const choices = useChoices();
  const detail = useQuery({
    queryKey: ["stock", "item", params.id],
    queryFn: () => api.get<ItemDetail>(`${itemsApi}/${params.id}`),
    enabled: editing,
  });
  const suppliers = useQuery({ queryKey: ["stock", "suppliers-for-form"], queryFn: () => api.get<{ items: { id: number; code: string; name: string }[] }>(`${suppliersApi}?per_page=100`) });
  const [links, setLinks] = useState<LinkRow[]>([]);

  useEffect(() => {
    if (!editing || !detail.data) return;
    setLinks(
      detail.data.suppliers.map((s) => ({
        key: nextKey++,
        id: s.id,
        supplier_id: String(s.supplier_id),
        supplier_sku: s.supplier_sku ?? "",
        unit_cost: s.unit_cost === null ? "" : String(s.unit_cost),
        minimum_order_quantity: s.minimum_order_quantity === null ? "" : String(s.minimum_order_quantity),
        lead_time_days: s.lead_time_days === null ? "" : String(s.lead_time_days),
        is_preferred: s.is_preferred,
      })),
    );
  }, [editing, detail.data]);

  if (editing && detail.isPending) return <Loading />;
  const item = detail.data?.item;
  const supplierOptions = (suppliers.data?.items ?? []).map((s) => ({ value: String(s.id), label: `${s.code} - ${s.name}` }));
  const currencies = currencyChoices(item?.currency_code ?? choices.data?.currencies?.[0] ?? "EUR")
    .concat((choices.data?.currencies ?? []).filter((c) => !["EUR", "USD", "GBP", "CHF"].includes(c)).map((c) => ({ value: c, label: c })));

  const fields: Field[] = ItemFormFields(currencies);
  const setLink = (key: number, change: Partial<LinkRow>) => setLinks((old) => old.map((l) => (l.key === key ? { ...l, ...change } : l)));

  const onSubmit = async (values: Values) => {
    const body: Values = {
      sku: values.sku,
      name: values.name,
      description: values.description || null,
      category: values.category || null,
      unit: values.unit || "pcs",
      currency_code: values.currency_code,
      barcode: values.barcode || null,
      default_cost: values.default_cost === "" ? null : values.default_cost,
      default_price: values.default_price === "" ? null : values.default_price,
      reorder_point: values.reorder_point === "" ? null : values.reorder_point,
      reorder_quantity: values.reorder_quantity === "" ? null : values.reorder_quantity,
      image_url: values.image_url || null,
      notes: values.notes || null,
      is_active: Boolean(values.is_active),
      is_trackable: Boolean(values.is_trackable),
      suppliers: links
        .filter((l) => l.supplier_id !== "")
        .map((l) => ({
          id: l.id,
          supplier_id: Number(l.supplier_id),
          supplier_sku: l.supplier_sku || null,
          unit_cost: l.unit_cost === "" ? null : l.unit_cost,
          minimum_order_quantity: l.minimum_order_quantity === "" ? null : l.minimum_order_quantity,
          lead_time_days: l.lead_time_days === "" ? null : Number(l.lead_time_days),
          is_preferred: l.is_preferred,
        })),
    };
    const reply = editing
      ? await api.put<{ item: { id: number } }>(`${itemsApi}/${params.id}`, body)
      : await api.post<{ item: { id: number } }>(itemsApi, body);
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(editing ? t("Stock item updated successfully.") : t("Stock item created successfully."));
    await navigate(`/inventory/items/${reply.item.id}`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Stock Item") : t("New Stock Item")}
        sub={editing ? t("Edit stock item") : t("Create or edit stock item")}
        back={{ to: editing ? `/inventory/items/${params.id}` : "/inventory", label: t("Stock Items") }}
      />
      <Card>
        <Form
          fields={fields}
          values={
            item
              ? { ...item }
              : { unit: "pcs", currency_code: currencies[0]?.value ?? "EUR", is_active: true, is_trackable: true }
          }
          submitLabel={t("Save")}
          onCancel={() => void navigate(editing ? `/inventory/items/${params.id}` : "/inventory")}
          onSubmit={onSubmit}
        >
          <div className="field">
            <strong>{t("Suppliers")}</strong>
            <p className="help">{t("Manage multiple suppliers for this item with different pricing.")}</p>
            <Stack gap="small">
              {links.map((link) => (
                <div className="row" key={link.key}>
                  <label className="field">
                    <span>{t("Supplier")}</span>
                    <select value={link.supplier_id} onChange={(e) => setLink(link.key, { supplier_id: e.target.value })}>
                      <option value="">{t("Select Supplier")}</option>
                      {supplierOptions.map((o) => (
                        <option key={o.value} value={o.value}>{o.label}</option>
                      ))}
                    </select>
                  </label>
                  <label className="field">
                    <span>{t("Supplier SKU")}</span>
                    <input value={link.supplier_sku} onChange={(e) => setLink(link.key, { supplier_sku: e.target.value })} />
                  </label>
                  <label className="field">
                    <span>{t("Unit Cost")}</span>
                    <input className="num-input" inputMode="decimal" value={link.unit_cost} onChange={(e) => setLink(link.key, { unit_cost: e.target.value })} />
                  </label>
                  <label className="field">
                    <span>{t("MOQ")}</span>
                    <input className="num-input" inputMode="decimal" value={link.minimum_order_quantity} onChange={(e) => setLink(link.key, { minimum_order_quantity: e.target.value })} />
                  </label>
                  <label className="field">
                    <span>{t("Lead Time (days)")}</span>
                    <input className="num-input" inputMode="numeric" value={link.lead_time_days} onChange={(e) => setLink(link.key, { lead_time_days: e.target.value })} />
                  </label>
                  <label className="check">
                    <input type="checkbox" checked={link.is_preferred} onChange={(e) => setLink(link.key, { is_preferred: e.target.checked })} />
                    <span>{t("Preferred")}</span>
                  </label>
                  <Button small variant="danger" onClick={() => setLinks((old) => old.filter((l) => l.key !== link.key))}>
                    {t("Remove")}
                  </Button>
                </div>
              ))}
            </Stack>
            <div className="row">
              <Button
                small
                onClick={() =>
                  setLinks((old) => [
                    ...old,
                    { key: nextKey++, supplier_id: "", supplier_sku: "", unit_cost: "", minimum_order_quantity: "", lead_time_days: "", is_preferred: false },
                  ])
                }
              >
                {t("Add Supplier")}
              </Button>
            </div>
            <Row>
              {!suppliers.isPending && !supplierOptions.length && (
                <span className="muted">
                  <LinkButton to="/inventory/suppliers/new" small>{t("Create Supplier")}</LinkButton>
                </span>
              )}
            </Row>
          </div>
        </Form>
      </Card>
    </Stack>
  );
}
