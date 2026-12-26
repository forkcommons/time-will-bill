import { api, Card, DataTable, DateText, LinkButton, Money, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { Name, PoStatusBadge, StockNav, ordersApi, poStatuses, useChoices } from "./parts.tsx";
import type { PurchaseOrder } from "./types/index.ts";

export default function PurchaseOrdersPage() {
  const can = useCan();
  const choices = useChoices();
  const suppliers = (choices.data?.suppliers ?? []).map((s) => ({ value: String(s.id), label: `${s.code} - ${s.name}` }));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Purchase Orders")}
        sub={t("Manage purchase orders to suppliers")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("manage_purchase_orders") ? <LinkButton to="/inventory/purchase-orders/new" variant="primary">{t("Create Purchase Order")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<PurchaseOrder>
          id="purchase-orders"
          load={(params) => api.get<Page<PurchaseOrder>>(ordersApi, params)}
          exports={[{ label: t("Export CSV"), path: `${ordersApi}/export.csv` }]}
          rowLink={(po) => `/inventory/purchase-orders/${po.id}`}
          filters={[
            { name: "status", label: t("Status"), options: poStatuses() },
            { name: "supplier_id", label: t("Supplier"), options: suppliers },
          ]}
          columns={[
            { id: "po_number", label: t("PO Number"), sort: true, render: (po) => <Name>{po.po_number}</Name> },
            { id: "supplier", label: t("Supplier"), render: (po) => <Name>{po.supplier_name}</Name> },
            { id: "order_date", label: t("Order Date"), sort: true, render: (po) => <DateText value={po.order_date} /> },
            { id: "expected_delivery_date", label: t("Expected Delivery"), render: (po) => <DateText value={po.expected_delivery_date} /> },
            { id: "status", label: t("Status"), sort: true, render: (po) => <PoStatusBadge status={po.status} /> },
            { id: "total_amount", label: t("Total Amount"), sort: true, end: true, render: (po) => <Money value={po.total_amount} currency={po.currency_code} /> },
          ]}
          empty={{
            title: t("No Purchase Orders Yet"),
            text: t("Create purchase orders to restock inventory from suppliers."),
            action: can("manage_purchase_orders") ? <LinkButton to="/inventory/purchase-orders/new" variant="primary">{t("Create Purchase Order")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
