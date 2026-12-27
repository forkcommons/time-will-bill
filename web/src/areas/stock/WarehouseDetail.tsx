import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import { api, Badge, Button, Card, ConfirmDelete, DateText, Facts, LinkButton, Loading, Num, PageHead, Stack, t, useCan, useToast } from "../../kit";
import { ActiveBadge, MovementBadge, Name, levelsApi, movementsApi, warehousesApi } from "./parts.tsx";
import type { Movement, Page as Paginated, StockLevel, Warehouse } from "./types/index.ts";

export default function WarehouseDetailPage() {
  const params = useParams();
  const id = params.id ?? "";
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [deleting, setDeleting] = useState(false);
  const warehouse = useQuery({ queryKey: ["stock", "warehouse", id], queryFn: () => api.get<{ warehouse: Warehouse }>(`${warehousesApi}/${id}`) });
  const levels = useQuery({ queryKey: ["stock", "levels", "warehouse", id], queryFn: () => api.get<Paginated<StockLevel>>(levelsApi, { warehouse_id: id, per_page: 100 }) });
  const movements = useQuery({ queryKey: ["stock", "movements", "warehouse", id], enabled: can("view_stock_history"), queryFn: () => api.get<Paginated<Movement>>(movementsApi, { warehouse_id: id, per_page: 10 }) });
  if (warehouse.isPending) return <Loading />;
  if (warehouse.error || !warehouse.data) return <Card><p>{t("This warehouse was not found.")}</p></Card>;
  const w = warehouse.data.warehouse;
  const rows = levels.data?.items ?? [];
  const recent = movements.data?.items ?? [];
  const refresh = () => client.invalidateQueries({ queryKey: ["stock"] });
  const deactivate = async () => {
    await api.del(`${warehousesApi}/${w.id}`);
    await refresh();
    toast(t("Warehouse deactivated successfully."));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={w.name}
        raw
        sub={<Name>{w.code}</Name>}
        back={{ to: "/inventory/warehouses", label: t("Warehouses") }}
        actions={
          <>
            {can("view_stock_levels") && <LinkButton to={`/inventory/stock-levels/warehouse/${w.id}`}>{t("View Stock Levels")}</LinkButton>}
            {can("manage_warehouses") && <LinkButton to={`/inventory/warehouses/${w.id}/edit`} variant="primary">{t("Edit")}</LinkButton>}
            {can("manage_warehouses") && w.is_active && <Button onClick={() => void deactivate()}>{t("Deactivate")}</Button>}
            {can("manage_warehouses") && <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete")}</Button>}
          </>
        }
      />
      <ConfirmDelete
        open={deleting}
        title={t("Delete Warehouse")}
        lost={t("Permanently delete this warehouse? This is only possible when there is no stock in the warehouse.")}
        label={t("Delete")}
        onClose={() => setDeleting(false)}
        onDelete={async () => {
          await api.del(`${warehousesApi}/${w.id}?hard=true`);
          await refresh();
          toast(t("Warehouse deleted successfully."));
          await navigate("/inventory/warehouses");
        }}
      />
      <Card title={t("Warehouse Details")}>
        <Facts
          items={[
            [t("Code"), <Name key="code">{w.code}</Name>],
            [t("Status"), <ActiveBadge key="status" active={w.is_active} />],
            [t("Contact Person"), <Name key="cp">{w.contact_person}</Name>],
            [t("Contact Email"), <Name key="ce">{w.contact_email}</Name>],
            [t("Contact Phone"), <Name key="cph">{w.contact_phone}</Name>],
          ]}
        />
        {w.address && <p><Name>{w.address}</Name></p>}
        {w.notes && <p className="muted"><Name>{w.notes}</Name></p>}
      </Card>
      <Card title={t("Stock Levels")}>
        {rows.length === 0 && <p className="muted">{t("No stock items in this warehouse.")}</p>}
        {rows.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Item")}</th>
                  <th scope="col">{t("SKU")}</th>
                  <th scope="col" className="end">{t("On Hand")}</th>
                  <th scope="col" className="end">{t("Reserved")}</th>
                  <th scope="col" className="end">{t("Available")}</th>
                  <th scope="col">{t("Location")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.stock_item.id}>
                    <td data-label={t("Item")}><Link to={`/inventory/items/${row.stock_item.id}`}><Name>{row.stock_item.name}</Name></Link></td>
                    <td data-label={t("SKU")}><Name>{row.stock_item.sku}</Name></td>
                    <td data-label={t("On Hand")} className="end"><Num value={row.quantity_on_hand} /></td>
                    <td data-label={t("Reserved")} className="end"><Num value={row.quantity_reserved} /></td>
                    <td data-label={t("Available")} className="end">
                      <Num value={row.quantity_available} />
                      {row.stock_item.reorder_point !== null && row.quantity_on_hand < row.stock_item.reorder_point && <> <Badge tone="warn">{t("Low Stock")}</Badge></>}
                    </td>
                    <td data-label={t("Location")}><Name>{row.location}</Name></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      {recent.length > 0 && (
        <Card title={t("Recent Stock Movements")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Item")}</th>
                  <th scope="col">{t("Type")}</th>
                  <th scope="col" className="end">{t("Quantity")}</th>
                  <th scope="col">{t("Reason")}</th>
                </tr>
              </thead>
              <tbody>
                {recent.map((m) => (
                  <tr key={m.id}>
                    <td data-label={t("Date")}><DateText value={m.moved_at} /></td>
                    <td data-label={t("Item")}><Link to={`/inventory/items/${m.stock_item_id}`}><Name>{m.stock_item_name}</Name></Link></td>
                    <td data-label={t("Type")}><MovementBadge type={m.movement_type} devalued={m.is_devalued} /></td>
                    <td data-label={t("Quantity")} className="end"><Num value={m.quantity} /></td>
                    <td data-label={t("Reason")}><Name>{m.reason}</Name></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </Stack>
  );
}
