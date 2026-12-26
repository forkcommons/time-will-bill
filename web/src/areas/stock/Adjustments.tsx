import { api, Card, DataTable, DateText, LinkButton, Num, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { MovementBadge, Name, StockNav, movementsApi, useChoices } from "./parts.tsx";
import type { Movement } from "./types/index.ts";

export default function AdjustmentsPage() {
  const can = useCan();
  const choices = useChoices();
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  const items = (choices.data?.items ?? []).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Stock Adjustments")}
        sub={t("View stock adjustments and corrections")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("manage_stock_movements") ? <LinkButton to="/inventory/adjustments/new" variant="primary">{t("New Adjustment")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<Movement>
          id="stock-adjustments"
          search={false}
          load={(params) => api.get<Page<Movement>>(movementsApi, { ...params, movement_type: "adjustment" })}
          filters={[
            { name: "warehouse_id", label: t("Warehouse"), options: warehouses },
            { name: "item_id", label: t("Stock Item"), options: items },
            { name: "date_from", label: t("Date From"), type: "date" },
            { name: "date_to", label: t("Date To"), type: "date" },
          ]}
          columns={[
            { id: "moved_at", label: t("Date"), sort: true, render: (m) => <DateText value={m.moved_at} /> },
            { id: "item", label: t("Item"), render: (m) => <Name>{`${m.stock_item_name ?? ""} (${m.stock_item_sku ?? ""})`}</Name> },
            { id: "warehouse", label: t("Warehouse"), render: (m) => <Name>{m.warehouse_code}</Name> },
            { id: "quantity", label: t("Quantity"), end: true, render: (m) => <Num value={m.quantity} /> },
            { id: "type", label: t("Type"), render: (m) => <MovementBadge type={m.movement_type} /> },
            { id: "reason", label: t("Reason"), render: (m) => <Name>{m.reason}</Name> },
            { id: "moved_by", label: t("User"), render: (m) => <Name>{m.moved_by_username}</Name> },
          ]}
          empty={{
            title: t("No Adjustments Yet"),
            text: t("Record inventory adjustments when counts differ from system quantities."),
            action: can("manage_stock_movements") ? <LinkButton to="/inventory/adjustments/new" variant="primary">{t("New Adjustment")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
