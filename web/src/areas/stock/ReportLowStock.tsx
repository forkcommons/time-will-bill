import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Card, LinkButton, Loading, Num, PageHead, Stack, t, useCan } from "../../kit";
import { Name, StockNav, reportsApi } from "./parts.tsx";
import type { LowStockReport } from "./types/index.ts";

export default function ReportLowStockPage() {
  const can = useCan();
  const query = useQuery({ queryKey: ["stock", "report-low-stock"], queryFn: () => api.get<LowStockReport>(`${reportsApi}/low-stock`) });
  const rows = query.data?.items ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Low Stock Report")}
        sub={t("Items below reorder point")}
        back={{ to: "/inventory/reports", label: t("Reports") }}
        actions={can("view_inventory") ? <LinkButton to="/inventory/low-stock">{t("Low Stock Alerts")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        {query.isPending && <Loading />}
        {query.data && rows.length === 0 && (
          <div className="empty">
            <h3>{t("All Stock Levels are Good")}</h3>
            <p>{t("No items are currently below their reorder point.")}</p>
          </div>
        )}
        {rows.length > 0 && (
          <>
            <p className="muted">{t("{count} items below their reorder point.", { count: rows.length })}</p>
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Item")}</th>
                    <th scope="col">{t("SKU")}</th>
                    <th scope="col">{t("Warehouse")}</th>
                    <th scope="col" className="end">{t("Quantity On Hand")}</th>
                    <th scope="col" className="end">{t("Reorder Point")}</th>
                    <th scope="col" className="end">{t("Shortfall")}</th>
                    <th scope="col" className="end">{t("Reorder Quantity")}</th>
                    <th scope="col">{t("Actions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row) => (
                    <tr key={`${row.item_id}-${row.warehouse_id}`}>
                      <td data-label={t("Item")}><Link to={`/inventory/items/${row.item_id}`}><Name>{row.item_name}</Name></Link></td>
                      <td data-label={t("SKU")}><Name>{row.item_sku}</Name></td>
                      <td data-label={t("Warehouse")}><Name>{row.warehouse_code}</Name></td>
                      <td data-label={t("Quantity On Hand")} className="end"><Num value={row.quantity_on_hand} /></td>
                      <td data-label={t("Reorder Point")} className="end"><Num value={row.reorder_point} /></td>
                      <td data-label={t("Shortfall")} className="end"><Num value={row.shortfall} /></td>
                      <td data-label={t("Reorder Quantity")} className="end"><Num value={row.reorder_quantity} /></td>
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
          </>
        )}
      </Card>
    </Stack>
  );
}
