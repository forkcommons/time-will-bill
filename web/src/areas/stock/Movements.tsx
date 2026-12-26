import { api, Card, DataTable, DateText, LinkButton, Money, Num, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { MovementBadge, Name, StockNav, movementTypes, movementsApi, referenceLabel, referenceTypes, useChoices } from "./parts.tsx";
import type { Movement } from "./types/index.ts";

export default function StockMovements() {
  const can = useCan();
  const choices = useChoices();
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  const items = (choices.data?.items ?? []).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Stock Movements")}
        sub={t("View inventory movement history")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("manage_stock_movements") ? <LinkButton to="/inventory/movements/new" variant="primary">{t("Record Movement")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<Movement>
          id="stock-movements"
          load={(params) => api.get<Page<Movement>>(movementsApi, params)}
          exports={[{ label: t("Export CSV"), path: `${movementsApi}/export.csv` }]}
          filters={[
            { name: "type", label: t("Movement Type"), options: movementTypes() },
            { name: "warehouse_id", label: t("Warehouse"), options: warehouses },
            { name: "item_id", label: t("Stock Item"), options: items },
            { name: "reference_type", label: t("Reference Type"), options: referenceTypes() },
            { name: "date_from", label: t("Date From"), type: "date" },
            { name: "date_to", label: t("Date To"), type: "date" },
          ]}
          columns={[
            { id: "moved_at", label: t("Date"), sort: true, render: (m) => <DateText value={m.moved_at} /> },
            { id: "item", label: t("Item"), render: (m) => <Name>{`${m.stock_item_name ?? ""} (${m.stock_item_sku ?? ""})`}</Name> },
            { id: "warehouse", label: t("Warehouse"), render: (m) => <Name>{m.warehouse_code}</Name> },
            { id: "movement_type", label: t("Type"), sort: true, render: (m) => <MovementBadge type={m.movement_type} devalued={m.is_devalued} /> },
            { id: "quantity", label: t("Quantity"), sort: true, end: true, render: (m) => <Num value={m.quantity} /> },
            { id: "unit_cost", label: t("Unit Cost"), end: true, render: (m) => <Money value={m.unit_cost ?? m.average_cost} /> },
            { id: "reference", label: t("Reference"), render: (m) => <Name>{referenceLabel(m.reference_type, m.reference_id)}</Name> },
            { id: "reason", label: t("Reason"), render: (m) => <Name>{m.reason}</Name> },
            { id: "moved_by", label: t("User"), render: (m) => <Name>{m.moved_by_username}</Name> },
          ]}
          empty={{
            title: t("No Stock Movements Yet"),
            text: t("Stock movements appear when you receive, transfer, or adjust inventory."),
          }}
        />
      </Card>
    </Stack>
  );
}
