import { api, Card, DataTable, DateText, Money, Num, PageHead, Stack, t, type Page } from "../../kit";
import { MovementBadge, Name, StockNav, movementTypes, reportsApi, useChoices } from "./parts.tsx";
import type { MovementHistoryReport, MovementHistoryRow } from "./types/index.ts";

export default function MovementHistoryPage() {
  const choices = useChoices();
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  const items = (choices.data?.items ?? []).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  return (
    <Stack gap="large">
      <PageHead title={t("Movement History Report")} sub={t("Detailed inventory movement log")} back={{ to: "/inventory/reports", label: t("Reports") }} />
      <StockNav />
      <Card>
        <DataTable<MovementHistoryRow>
          id="movement-history-report"
          search={false}
          load={async (params) => {
            const report = await api.get<MovementHistoryReport>(`${reportsApi}/movement-history`, params);
            const page: Page<MovementHistoryRow> = {
              items: report.movements,
              total: report.total_movements,
              page: report.pagination?.page ?? 1,
              per_page: report.pagination?.per_page ?? Number(params.per_page ?? 25),
            };
            return page;
          }}
          filters={[
            { name: "warehouse_id", label: t("Warehouse"), options: warehouses },
            { name: "item_id", label: t("Stock Item"), options: items },
            { name: "movement_type", label: t("Movement Type"), options: movementTypes() },
            { name: "date_from", label: t("Date From"), type: "date" },
            { name: "date_to", label: t("Date To"), type: "date" },
          ]}
          columns={[
            { id: "date", label: t("Date"), render: (m) => <DateText value={m.date} /> },
            { id: "item", label: t("Item"), render: (m) => <Name>{`${m.item_name ?? ""} (${m.item_sku ?? ""})`}</Name> },
            { id: "warehouse", label: t("Warehouse"), render: (m) => <Name>{m.warehouse_name}</Name> },
            { id: "type", label: t("Type"), render: (m) => <MovementBadge type={m.type} devalued={m.is_devalued} /> },
            { id: "quantity", label: t("Quantity"), end: true, render: (m) => <Num value={m.quantity} /> },
            { id: "unit_cost", label: t("Unit Cost"), end: true, render: (m) => <Money value={m.unit_cost} /> },
            { id: "reference", label: t("Reference"), render: (m) => <Name>{m.reference}</Name> },
            { id: "reason", label: t("Reason"), render: (m) => <Name>{m.reason}</Name> },
            { id: "user", label: t("User"), render: (m) => <Name>{m.moved_by_username}</Name> },
          ]}
          empty={{ title: t("No movements found."), text: t("Change the filters to see more.") }}
        />
      </Card>
    </Stack>
  );
}
