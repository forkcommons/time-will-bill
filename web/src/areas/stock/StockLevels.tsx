import { useSearchParams, useParams, Link } from "react-router";
import { api, Badge, Card, DataTable, LinkButton, Num, PageHead, Stack, t, withParams, type Page } from "../../kit";
import { Name, StockNav, levelsApi, useChoices } from "./parts.tsx";
import type { StockLevel } from "./types/index.ts";

export default function StockLevelsPage() {
  const params = useParams();
  const [search] = useSearchParams();
  const choices = useChoices();
  const warehouseId = params.warehouse_id ? Number(params.warehouse_id) : undefined;
  const itemId = params.item_id ? Number(params.item_id) : undefined;

  const exportQuery: Record<string, string | number> = {};
  for (const key of ["category", "low_stock"]) {
    const value = search.get(key);
    if (value) exportQuery[key] = value;
  }
  if (warehouseId) exportQuery.warehouse_id = warehouseId;

  const categories = (choices.data?.categories ?? []).map((c) => ({ value: c, label: c }));
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));

  return (
    <Stack gap="large">
      <PageHead
        title={t("Stock Levels")}
        sub={t("View inventory levels across warehouses")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={
          <a className="btn quiet" href={withParams(`${levelsApi}/export.csv`, exportQuery)} download>
            {t("Export CSV")}
          </a>
        }
      />
      <StockNav />
      <Card>
        <DataTable<StockLevel>
          id="stock-levels"
          load={(params) => api.get<Page<StockLevel>>(levelsApi, { ...params, warehouse_id: warehouseId, stock_item_id: itemId })}
          filters={[
            ...(warehouseId ? [] : [{ name: "warehouse_id", label: t("Warehouse"), options: warehouses }]),
            { name: "category", label: t("Category"), options: categories },
            { name: "low_stock", label: t("Stock"), options: [{ value: "true", label: t("Low stock only") }] },
          ]}
          columns={[
            {
              id: "warehouse",
              label: t("Warehouse"),
              render: (row) => (
                <Link to={`/inventory/warehouses/${row.warehouse.id}`}>
                  <Name>{`${row.warehouse.code} - ${row.warehouse.name}`}</Name>
                </Link>
              ),
            },
            {
              id: "item",
              label: t("Item"),
              render: (row) => (
                <Link to={`/inventory/items/${row.stock_item.id}`}>
                  <Name>{`${row.stock_item.name} (${row.stock_item.sku})`}</Name>
                </Link>
              ),
            },
            { id: "quantity_on_hand", label: t("On Hand"), end: true, render: (row) => <Num value={row.quantity_on_hand} /> },
            { id: "quantity_reserved", label: t("Reserved"), end: true, render: (row) => <Num value={row.quantity_reserved} /> },
            {
              id: "quantity_available",
              label: t("Available"),
              end: true,
              render: (row) => (
                <span className="row end">
                  <Num value={row.quantity_available} />
                  {row.stock_item.reorder_point !== null && row.quantity_on_hand < row.stock_item.reorder_point && <Badge tone="warn">{t("Low Stock")}</Badge>}
                </span>
              ),
            },
            { id: "location", label: t("Location"), render: (row) => <Name>{row.location}</Name> },
          ]}
          empty={{
            title: t("No Stock Levels Yet"),
            text: t("Stock levels appear once items are received into warehouses."),
            action: <LinkButton to="/inventory/movements/new" variant="primary">{t("Record Movement")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
