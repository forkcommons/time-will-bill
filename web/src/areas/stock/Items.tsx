import { api, Badge, Card, DataTable, LinkButton, Num, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { ActiveBadge, Name, StockNav, itemsApi, useChoices } from "./parts.tsx";
import type { StockItem } from "./types/index.ts";

export default function StockItems() {
  const can = useCan();
  const choices = useChoices();
  const categories = (choices.data?.categories ?? []).map((c) => ({ value: c, label: c }));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Stock Items")}
        sub={t("Manage your inventory items")}
        actions={can("manage_stock_items") ? <LinkButton to="/inventory/items/new" variant="primary">{t("Create Stock Item")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<StockItem>
          id="stock-items"
          load={(params) => api.get<Page<StockItem>>(itemsApi, params)}
          rowLink={(item) => `/inventory/items/${item.id}`}
          filters={[
            { name: "category", label: t("Category"), options: categories },
            { name: "active", label: t("Status"), options: [{ value: "false", label: t("Include inactive") }] },
            { name: "low_stock", label: t("Stock"), options: [{ value: "true", label: t("Low stock only") }] },
          ]}
          columns={[
            { id: "sku", label: t("SKU"), sort: true, render: (item) => <Name>{item.sku}</Name> },
            { id: "name", label: t("Name"), sort: true, render: (item) => <Name>{item.name}</Name> },
            { id: "category", label: t("Category"), sort: true, render: (item) => <Name>{item.category}</Name> },
            { id: "unit", label: t("Unit"), render: (item) => <Name>{item.unit}</Name> },
            {
              id: "total_quantity_on_hand",
              label: t("Total Qty"),
              end: true,
              render: (item) => (item.is_trackable ? <Num value={item.total_quantity_on_hand ?? 0} /> : <span className="muted">{t("N/A")}</span>),
            },
            {
              id: "total_quantity_available",
              label: t("Available"),
              end: true,
              render: (item) =>
                item.is_trackable ? (
                  <span className="row end">
                    <Num value={item.total_quantity_available ?? 0} />
                    {item.is_low_stock && <Badge tone="warn">{t("Low Stock")}</Badge>}
                  </span>
                ) : (
                  <span className="muted">{t("N/A")}</span>
                ),
            },
            { id: "is_active", label: t("Status"), render: (item) => <ActiveBadge active={item.is_active} /> },
          ]}
          empty={{
            title: t("No Stock Items Yet"),
            text: t("Create stock items to track quantities, locations, and movements."),
            action: can("manage_stock_items") ? <LinkButton to="/inventory/items/new" variant="primary">{t("Create Stock Item")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
