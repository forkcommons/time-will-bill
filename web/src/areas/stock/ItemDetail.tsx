import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import { api, Badge, Button, Card, ConfirmDelete, Data, DateText, Facts, Grid, LinkButton, Loading, Money, Num, PageHead, Stack, t, useCan, useLive, useToast } from "../../kit";
import { ActiveBadge, MovementBadge, Name, ReservationBadge, itemsApi } from "./parts.tsx";
import type { ItemDetail as Detail } from "./types/index.ts";

export default function ItemDetailPage() {
  const params = useParams();
  const id = params.id ?? "";
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [deleting, setDeleting] = useState(false);
  const query = useQuery({ queryKey: ["stock", "item", id], queryFn: () => api.get<Detail>(`${itemsApi}/${id}`) });
  useLive("stock_item.", () => void query.refetch());
  const refresh = () => client.invalidateQueries({ queryKey: ["stock"] });

  if (query.isPending) return <Loading />;
  if (query.error || !query.data) {
    return <Card><p>{t("This stock item was not found.")}</p></Card>;
  }
  const { item, suppliers, stock_levels, lots, recent_movements, active_reservations } = query.data;
  const canManage = can("manage_stock_items");
  const deactivate = async () => {
    await api.del(`${itemsApi}/${item.id}`);
    await refresh();
    toast(t("Stock item deactivated successfully."));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={item.name}
        raw
        sub={<Name>{item.sku}</Name>}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={
          <>
            {canManage && <LinkButton to={`/inventory/items/${item.id}/edit`} variant="primary">{t("Edit")}</LinkButton>}
            {can("view_stock_history") && <LinkButton to={`/inventory/items/${item.id}/history`}>{t("History")}</LinkButton>}
            {can("view_stock_levels") && <LinkButton to={`/inventory/stock-levels/item/${item.id}`}>{t("Stock Levels")}</LinkButton>}
            {canManage && item.is_active && <Button onClick={() => void deactivate()}>{t("Deactivate")}</Button>}
            {canManage && <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete")}</Button>}
          </>
        }
      />
      <ConfirmDelete
        open={deleting}
        title={t("Delete Stock Item")}
        lost={t("Permanently delete this stock item? This is only possible when there is no stock or movement history.")}
        label={t("Delete")}
        onClose={() => setDeleting(false)}
        onDelete={async () => {
          await api.del(`${itemsApi}/${item.id}?hard=true`);
          await refresh();
          toast(t("Stock item deleted successfully."));
          await navigate("/inventory");
        }}
      />
      <Grid min={20}>
        <Card title={t("Item Details")}>
          <Facts
            items={[
              [t("SKU"), <Name key="sku">{item.sku}</Name>],
              [t("Category"), <Name key="cat">{item.category}</Name>],
              [t("Unit"), <Name key="unit">{item.unit}</Name>],
              [t("Barcode"), <Name key="barcode">{item.barcode}</Name>],
              [t("Status"), <ActiveBadge key="status" active={item.is_active} />],
              [t("Trackable"), <Badge key="tr" tone={item.is_trackable ? "info" : "neutral"}>{item.is_trackable ? t("Yes") : t("No")}</Badge>],
              [t("Default Cost"), <Money key="cost" value={item.default_cost} currency={item.currency_code} />],
              [t("Default Price"), <Money key="price" value={item.default_price} currency={item.currency_code} />],
              [t("Reorder Point"), <Num key="rp" value={item.reorder_point ?? 0} />],
              [t("Reorder Quantity"), <Num key="rq" value={item.reorder_quantity ?? 0} />],
            ]}
          />
          {item.description && <p><Data>{item.description}</Data></p>}
          {item.notes && <p className="muted"><Data>{item.notes}</Data></p>}
        </Card>
        <Card title={t("Summary")}>
          {item.is_trackable ? (
            <Stack gap="small">
              <Facts
                items={[
                  [t("Total On Hand"), <Num key="h" value={item.total_quantity_on_hand ?? 0} />],
                  [t("Total Reserved"), <Num key="r" value={item.total_quantity_reserved ?? 0} />],
                  [t("Total Available"), <Num key="a" value={item.total_quantity_available ?? 0} />],
                ]}
              />
              {item.is_low_stock && <p><Badge tone="warn">{t("Low Stock Alert")}</Badge></p>}
            </Stack>
          ) : (
            <p className="muted">{t("This item is not trackable.")}</p>
          )}
          {suppliers.length > 0 && (
            <>
              <h3>{t("Suppliers")}</h3>
              <Stack gap="small">
                {suppliers.map((link) => (
                  <div key={link.id}>
                    {link.supplier_company && <Link to={`/inventory/suppliers/${link.supplier_id}`}><Data>{link.supplier_company}</Data></Link>}
                    {link.is_preferred && <> <Badge tone="info">{t("Preferred")}</Badge></>}
                    <div className="muted row">
                      <Money value={link.unit_cost} currency={link.currency_code} />
                      {link.supplier_sku && <Name>{link.supplier_sku}</Name>}
                    </div>
                  </div>
                ))}
              </Stack>
            </>
          )}
        </Card>
      </Grid>

      {item.is_trackable && stock_levels.length > 0 && (
        <Card title={t("Stock Levels by Warehouse")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Warehouse")}</th>
                  <th scope="col" className="end">{t("On Hand")}</th>
                  <th scope="col" className="end">{t("Reserved")}</th>
                  <th scope="col" className="end">{t("Available")}</th>
                  <th scope="col">{t("Location")}</th>
                </tr>
              </thead>
              <tbody>
                {stock_levels.map((level) => (
                  <tr key={level.warehouse.id}>
                    <td data-label={t("Warehouse")}>
                      <Link to={`/inventory/warehouses/${level.warehouse.id}`}>{level.warehouse.code} - {level.warehouse.name}</Link>
                    </td>
                    <td data-label={t("On Hand")} className="end"><Num value={level.quantity_on_hand} /></td>
                    <td data-label={t("Reserved")} className="end"><Num value={level.quantity_reserved} /></td>
                    <td data-label={t("Available")} className="end">
                      <Num value={level.quantity_available} />
                      {item.reorder_point !== null && level.quantity_on_hand < item.reorder_point && <> <Badge tone="warn">{t("Low Stock")}</Badge></>}
                    </td>
                    <td data-label={t("Location")}><Name>{level.location}</Name></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      {lots.length > 0 && (
        <Card title={t("Stock Breakdown by Valuation")}>
          <p className="muted">{t("Detailed breakdown showing remaining stock with different devaluation rates")}</p>
          <Stack gap="large">
            {lots.map((group) => (
              <div key={group.warehouse_id}>
                <h3><Link to={`/inventory/warehouses/${group.warehouse_id}`}>{group.warehouse_code} - {group.warehouse_name}</Link></h3>
                <div className="table-wrap">
                  <table className="cards">
                    <thead>
                      <tr>
                        <th scope="col" className="end">{t("Quantity")}</th>
                        <th scope="col" className="end">{t("Unit Cost")}</th>
                        <th scope="col">{t("Devaluation")}</th>
                        <th scope="col">{t("Status")}</th>
                        <th scope="col">{t("Created")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {group.lots.map((lot, index) => (
                        <tr key={index}>
                          <td data-label={t("Quantity")} className="end"><Num value={lot.quantity} /> {item.unit}</td>
                          <td data-label={t("Unit Cost")} className="end"><Money value={lot.unit_cost} currency={item.currency_code} /></td>
                          <td data-label={t("Devaluation")}>
                            {lot.is_devalued && lot.devaluation_percentage !== null ? (
                              <Badge tone="bad">{lot.devaluation_percentage}%</Badge>
                            ) : (
                              <Badge tone="good">{t("No devaluation")}</Badge>
                            )}
                          </td>
                          <td data-label={t("Status")}>
                            <Badge tone={lot.lot_type === "devalued" ? "warn" : "info"}>{lot.lot_type === "devalued" ? t("Devalued") : t("Normal")}</Badge>
                          </td>
                          <td data-label={t("Created")}><DateText value={lot.created_at} /></td>
                        </tr>
                      ))}
                    </tbody>
                    <tfoot>
                      <tr>
                        <td className="end"><Num value={group.total_quantity} /> {item.unit}</td>
                        <td className="end"><Money value={group.total_value} currency={item.currency_code} /></td>
                        <td colSpan={3}>{t("Total")}</td>
                      </tr>
                    </tfoot>
                  </table>
                </div>
              </div>
            ))}
          </Stack>
        </Card>
      )}

      {recent_movements.length > 0 && (
        <Card title={t("Recent Stock Movements")} actions={<LinkButton to={`/inventory/items/${item.id}/history`} small>{t("History")}</LinkButton>}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Type")}</th>
                  <th scope="col">{t("Warehouse")}</th>
                  <th scope="col" className="end">{t("Quantity")}</th>
                  <th scope="col">{t("Reason")}</th>
                </tr>
              </thead>
              <tbody>
                {recent_movements.map((m) => (
                  <tr key={m.id}>
                    <td data-label={t("Date")}><DateText value={m.moved_at} /></td>
                    <td data-label={t("Type")}><MovementBadge type={m.movement_type} devalued={m.is_devalued} /></td>
                    <td data-label={t("Warehouse")}><Name>{m.warehouse_code}</Name></td>
                    <td data-label={t("Quantity")} className="end">
                      <Num value={m.quantity} />
                    </td>
                    <td data-label={t("Reason")}><Name>{m.reason}</Name></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      {active_reservations.length > 0 && (
        <Card title={t("Active Reservations")}>
          <Stack gap="small">
            {active_reservations.map((r) => (
              <div key={r.id} className="row between">
                <span>
                  <strong><Num value={r.quantity} /> {item.unit}</strong> · {r.reservation_type} #{r.reservation_id} · <Name>{r.warehouse_code}</Name>
                </span>
                <ReservationBadge status={r.status} />
              </div>
            ))}
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
