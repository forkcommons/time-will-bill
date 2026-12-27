import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import { useSees, api, Button, Card, ConfirmDelete, Facts, Form, LinkButton, Loading, Money, Num, PageHead, Stack, t, today, useCan, useSettings, useToast, type Values } from "../../kit";
import { Name, PoStatusBadge, ordersApi, useChoices } from "./parts.tsx";
import type { PurchaseOrder } from "./types/index.ts";

export default function PurchaseOrderDetailPage() {
  const sees = useSees();
  const params = useParams();
  const id = params.id ?? "";
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const settings = useSettings();
  const choices = useChoices();
  const [cancelling, setCancelling] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const query = useQuery({ queryKey: ["stock", "order", id], queryFn: () => api.get<{ purchase_order: PurchaseOrder }>(`${ordersApi}/${id}`) });
  if (query.isPending) return <Loading />;
  if (query.error || !query.data) return <Card><p>{t("This purchase order was not found.")}</p></Card>;
  const o = query.data.purchase_order;
  const canManage = can("manage_purchase_orders");
  const refresh = () => client.invalidateQueries({ queryKey: ["stock"] });

  const send = async () => {
    try {
      await api.post(`${ordersApi}/${o.id}/send`, {});
      await refresh();
      toast(t("Purchase order marked as sent."));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const email = async () => {
    try {
      const reply = await api.post<{ recipient: string }>(`${ordersApi}/${o.id}/email`, {});
      if (o.status === "draft") await api.post(`${ordersApi}/${o.id}/send`, {});
      await refresh();
      toast(t("Purchase order emailed to {email}.", { email: reply.recipient }));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const receive = async (values: Values) => {
    const items = o.items.map((item) => ({
      item_id: item.id,
      quantity_received: values[`received_${item.id}`] === "" || values[`received_${item.id}`] === undefined ? null : values[`received_${item.id}`],
    }));
    await api.post(`${ordersApi}/${o.id}/receive`, {
      warehouse_id: Number(values.warehouse_id),
      received_date: values.received_date || null,
      items,
    });
    await refresh();
    toast(t("Purchase order marked as received and stock updated."));
  };
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  const defaultWarehouse = o.items.find((item) => item.warehouse_id !== null)?.warehouse_id ?? "";
  const canReceive = canManage && o.status !== "received" && o.status !== "cancelled";

  return (
    <Stack gap="large">
      <PageHead
        title={o.po_number}
        raw
        sub={<span className="row"><PoStatusBadge status={o.status} /> <Name>{o.supplier_name}</Name></span>}
        back={{ to: "/inventory/purchase-orders", label: t("Purchase Orders") }}
        actions={
          <>
            {sees.costs && <a className="btn plain" href={`${ordersApi}/${o.id}/pdf`} download>{t("PDF")}</a>}
            {canManage && <Button onClick={() => void email()}>{t("Email PDF")}</Button>}
            {canManage && o.status === "draft" && <LinkButton to={`/inventory/purchase-orders/${o.id}/edit`} variant="primary">{t("Edit")}</LinkButton>}
            {canManage && o.status === "draft" && <Button onClick={() => void send()}>{t("Send")}</Button>}
            {canManage && o.status !== "received" && o.status !== "cancelled" && <Button onClick={() => setCancelling(true)}>{t("Cancel")}</Button>}
            {canManage && o.status === "draft" && <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete")}</Button>}
          </>
        }
      />
      <ConfirmDelete
        open={cancelling}
        title={t("Cancel Purchase Order")}
        lost={t("Are you sure you want to cancel this purchase order?")}
        label={t("Cancel Purchase Order")}
        onClose={() => setCancelling(false)}
        onDelete={async () => {
          await api.post(`${ordersApi}/${o.id}/cancel`, {});
          await refresh();
          toast(t("Purchase order cancelled successfully."));
        }}
      />
      <ConfirmDelete
        open={deleting}
        title={t("Delete Purchase Order")}
        lost={t("Are you sure you want to delete this purchase order?")}
        label={t("Delete")}
        onClose={() => setDeleting(false)}
        onDelete={async () => {
          await api.del(`${ordersApi}/${o.id}`);
          await refresh();
          toast(t("Purchase order deleted successfully."));
          await navigate("/inventory/purchase-orders");
        }}
      />
      <Facts
        items={[
          [t("PO Number"), <Name key="num">{o.po_number}</Name>],
          [t("Status"), <PoStatusBadge key="st" status={o.status} />],
          [t("Supplier"), o.supplier_name ? <Link key="sup" to={`/inventory/suppliers/${o.supplier_id}`}><Name>{o.supplier_name}</Name></Link> : "—"],
          [t("Order Date"), <span key="od" data-fmt="">{o.order_date}</span>],
          [t("Expected Delivery"), o.expected_delivery_date ? <span key="ed" data-fmt="">{o.expected_delivery_date}</span> : "—"],
          [t("Received Date"), o.received_date ? <span key="rd" data-fmt="">{o.received_date}</span> : "—"],
          [t("Currency"), <Name key="cur">{o.currency_code}</Name>],
        ]}
      />
      {o.notes && <Card title={t("Notes")}><p><Name>{o.notes}</Name></p></Card>}
      {o.internal_notes && <Card title={t("Internal Notes")}><p><Name>{o.internal_notes}</Name></p></Card>}
      <Card title={t("Items")}>
        {o.items.length === 0 && <p className="muted">{t("No items in this purchase order.")}</p>}
        {o.items.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Item")}</th>
                  <th scope="col">{t("Description")}</th>
                  <th scope="col" className="end">{t("Quantity Ordered")}</th>
                  <th scope="col" className="end">{t("Quantity Received")}</th>
                  <th scope="col" className="end">{t("Unit Cost")}</th>
                  <th scope="col" className="end">{t("Line Total")}</th>
                </tr>
              </thead>
              <tbody>
                {o.items.map((item) => (
                  <tr key={item.id}>
                    <td data-label={t("Item")}>
                      {item.stock_item_id !== null ? (
                        <Link to={`/inventory/items/${item.stock_item_id}`}><Name>{item.stock_item_sku}</Name></Link>
                      ) : (
                        <Name>{item.supplier_sku}</Name>
                      )}
                    </td>
                    <td data-label={t("Description")}><Name>{item.description}</Name></td>
                    <td data-label={t("Quantity Ordered")} className="end"><Num value={item.quantity_ordered} /></td>
                    <td data-label={t("Quantity Received")} className="end"><Num value={item.quantity_received} /></td>
                    <td data-label={t("Unit Cost")} className="end"><Money value={item.unit_cost} currency={item.currency_code} /></td>
                    <td data-label={t("Line Total")} className="end"><Money value={item.line_total} currency={item.currency_code} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <Facts
          items={[
            [t("Subtotal"), <Money key="sub" value={o.subtotal} currency={o.currency_code} />],
            [t("Shipping"), <Money key="ship" value={o.shipping_cost} currency={o.currency_code} />],
            [t("Tax"), <Money key="tax" value={o.tax_amount} currency={o.currency_code} />],
            [t("Total Amount"), <Money key="tot" value={o.total_amount} currency={o.currency_code} />],
          ]}
        />
      </Card>
      {canReceive && (
        <Card title={t("Receive Purchase Order")}>
          <Form
            fields={[
              { name: "received_date", label: t("Received Date"), type: "date" },
              { name: "warehouse_id", label: t("Destination Warehouse"), type: "choice", required: true, options: warehouses, placeholder: t("Select Warehouse") },
              ...o.items.map((item) => ({
                name: `received_${item.id}`,
                label: `${item.description}`,
                type: "number" as const,
                help: `${t("Ordered")}: ${item.quantity_ordered}`,
              })),
            ]}
            values={{
              received_date: today(settings.timezone),
              warehouse_id: defaultWarehouse === "" ? "" : String(defaultWarehouse),
              ...Object.fromEntries(o.items.map((item) => [`received_${item.id}`, String(item.quantity_received || item.quantity_ordered)])),
            }}
            submitLabel={t("Mark as Received")}
            onSubmit={receive}
          />
        </Card>
      )}
    </Stack>
  );
}
