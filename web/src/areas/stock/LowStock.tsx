import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Card, LinkButton, Loading, Num, PageHead, Stack, t, useCan } from "../../kit";
import { Name, StockNav } from "./parts.tsx";
import type { LowStockReport } from "./types/index.ts";

export default function LowStockPage() {
  const can = useCan();
  const query = useQuery({ queryKey: ["stock", "low-stock"], queryFn: () => api.get<LowStockReport>("/api/v1/inventory/low-stock") });
  const rows = query.data?.items ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Low Stock Alerts")}
        sub={t("Items below reorder point")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("view_inventory_reports") ? <LinkButton to="/inventory/reports/low-stock">{t("Low Stock Report")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        {query.isPending && <Loading />}
        {query.data && rows.length === 0 && (
          <div className="empty">
            <h3>{t("No Low Stock Alerts")}</h3>
            <p>{t("All tracked items are above their reorder points.")}</p>
          </div>
        )}
        {rows.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Warehouse")}</th>
                  <th scope="col">{t("Item")}</th>
                  <th scope="col" className="end">{t("On Hand")}</th>
                  <th scope="col" className="end">{t("Reorder Point")}</th>
                  <th scope="col" className="end">{t("Shortfall")}</th>
                  <th scope="col" className="end">{t("Reorder Qty")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={`${row.item_id}-${row.warehouse_id}`}>
                    <td data-label={t("Warehouse")}><Name>{`${row.warehouse_code ?? ""} - ${row.warehouse_name ?? ""}`}</Name></td>
                    <td data-label={t("Item")}>
                      <Link to={`/inventory/items/${row.item_id}`}><Name>{`${row.item_name} (${row.item_sku})`}</Name></Link>
                    </td>
                    <td data-label={t("On Hand")} className="end"><Num value={row.quantity_on_hand} /></td>
                    <td data-label={t("Reorder Point")} className="end"><Num value={row.reorder_point} /></td>
                    <td data-label={t("Shortfall")} className="end"><Num value={row.shortfall} /></td>
                    <td data-label={t("Reorder Qty")} className="end"><Num value={row.reorder_quantity} /></td>
                    <td data-label={t("Actions")}>
                      {can("manage_purchase_orders") && (
                        <Link to={`/inventory/purchase-orders/new?stock_item_id=${row.item_id}&warehouse_id=${row.warehouse_id}&quantity=${row.reorder_quantity > 0 ? row.reorder_quantity : row.shortfall}`}>
                          {t("Create PO")}
                        </Link>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </Stack>
  );
}
