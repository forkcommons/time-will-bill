import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Card, DataTable, DateText, Loading, Money, Num, PageHead, Stack, t, type Page } from "../../kit";
import { MovementBadge, Name, movementTypes, referenceLabel, useChoices, movementsApi, itemsApi } from "./parts.tsx";
import type { Movement, StockItem } from "./types/index.ts";

export default function ItemHistoryPage() {
  const params = useParams();
  const id = params.id ?? "";
  const choices = useChoices();
  const item = useQuery({ queryKey: ["stock", "item", id], queryFn: () => api.get<{ item: StockItem }>(`${itemsApi}/${id}`) });
  if (item.isPending) return <Loading />;
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Movement History")}
        sub={item.data ? `${item.data.item.name} (${item.data.item.sku})` : undefined}
        back={{ to: `/inventory/items/${id}`, label: item.data?.item.name ?? t("Stock Items") }}
      />
      <Card>
        <DataTable<Movement>
          id={`item-history-${id}`}
          search={false}
          load={(params) => api.get<Page<Movement>>(movementsApi, { ...params, item_id: id })}
          filters={[
            { name: "warehouse_id", label: t("Warehouse"), options: warehouses },
            { name: "movement_type", label: t("Movement Type"), options: movementTypes() },
            { name: "date_from", label: t("Date From"), type: "date" },
            { name: "date_to", label: t("Date To"), type: "date" },
          ]}
          columns={[
            { id: "moved_at", label: t("Date"), sort: true, render: (m) => <DateText value={m.moved_at} /> },
            { id: "warehouse", label: t("Warehouse"), render: (m) => <Name>{m.warehouse_code}</Name> },
            { id: "type", label: t("Type"), render: (m) => <MovementBadge type={m.movement_type} devalued={m.is_devalued} /> },
            { id: "quantity", label: t("Quantity"), sort: true, end: true, render: (m) => <Num value={m.quantity} /> },
            { id: "unit_cost", label: t("Unit Cost"), end: true, render: (m) => <Money value={m.unit_cost ?? m.average_cost} /> },
            { id: "reference", label: t("Reference"), render: (m) => <Name>{referenceLabel(m.reference_type, m.reference_id)}</Name> },
            { id: "reason", label: t("Reason"), render: (m) => <Name>{m.reason}</Name> },
            { id: "user", label: t("User"), render: (m) => <Name>{m.moved_by_username}</Name> },
          ]}
          empty={{ title: t("No movement history found for this item."), text: t("Stock movements appear when items are received, transferred, or adjusted.") }}
        />
      </Card>
    </Stack>
  );
}
