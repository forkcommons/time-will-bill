import { api, Card, DataTable, DateText, LinkButton, Num, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { Name, StockNav, transfersApi } from "./parts.tsx";
import type { TransferRow } from "./types/index.ts";

export default function TransfersPage() {
  const can = useCan();
  return (
    <Stack gap="large">
      <PageHead
        title={t("Stock Transfers")}
        sub={t("View transfers between warehouses")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("transfer_stock") ? <LinkButton to="/inventory/transfers/new" variant="primary">{t("New Transfer")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<TransferRow>
          id="stock-transfers"
          search={false}
          load={(params) => api.get<Page<TransferRow>>(transfersApi, params)}
          rowKey={(row) => row.reference_id}
          filters={[
            { name: "date_from", label: t("Date From"), type: "date" },
            { name: "date_to", label: t("Date To"), type: "date" },
          ]}
          columns={[
            { id: "moved_at", label: t("Date"), render: (row) => <DateText value={row.moved_at} /> },
            { id: "item", label: t("Item"), render: (row) => <Name>{`${row.stock_item_name ?? ""} (${row.stock_item_sku ?? ""})`}</Name> },
            { id: "from", label: t("From Warehouse"), render: (row) => <Name>{row.from_warehouse_code}</Name> },
            { id: "to", label: t("To Warehouse"), render: (row) => <Name>{row.to_warehouse_code}</Name> },
            { id: "quantity", label: t("Quantity"), end: true, render: (row) => <Num value={row.quantity} /> },
            { id: "user", label: t("User"), render: (row) => <Name>{row.moved_by_username}</Name> },
          ]}
          empty={{
            title: t("No Transfers Yet"),
            text: t("Transfer stock between warehouses to balance inventory."),
            action: can("transfer_stock") ? <LinkButton to="/inventory/transfers/new" variant="primary">{t("Create Transfer")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
