import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useParams } from "react-router";
import { api, Button, Card, ConfirmDelete, Facts, LinkButton, Loading, Money, Num, PageHead, Stack, t, useCan, useToast } from "../../kit";
import { ActiveBadge, Name, suppliersApi } from "./parts.tsx";
import type { Supplier, SupplierStockItem } from "./types/index.ts";

export default function SupplierDetailPage() {
  const params = useParams();
  const id = params.id ?? "";
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [deactivating, setDeactivating] = useState(false);
  const supplier = useQuery({ queryKey: ["stock", "supplier", id], queryFn: () => api.get<{ supplier: Supplier }>(`${suppliersApi}/${id}`) });
  const items = useQuery({ queryKey: ["stock", "supplier-items", id], queryFn: () => api.get<{ items: SupplierStockItem[] }>(`${suppliersApi}/${id}/stock-items`) });
  if (supplier.isPending) return <Loading />;
  if (supplier.error || !supplier.data) {
    return <Card><p>{t("This supplier was not found.")}</p></Card>;
  }
  const s = supplier.data.supplier;
  const refresh = () => client.invalidateQueries({ queryKey: ["stock"] });
  const rows = items.data?.items ?? [];

  return (
    <Stack gap="large">
      <PageHead
        title={s.name}
        raw
        sub={<Name>{s.code}</Name>}
        back={{ to: "/inventory/suppliers", label: t("Suppliers") }}
        actions={
          <>
            {can("manage_suppliers") && <LinkButton to={`/inventory/suppliers/${s.id}/edit`} variant="primary">{t("Edit")}</LinkButton>}
            {can("manage_suppliers") && s.is_active && <Button onClick={() => setDeactivating(true)}>{t("Deactivate")}</Button>}
          </>
        }
      />
      <ConfirmDelete
        open={deactivating}
        title={t("Deactivate Supplier")}
        lost={t("Deactivate this supplier? Historical purchase orders and links will be preserved.")}
        label={t("Deactivate")}
        onClose={() => setDeactivating(false)}
        onDelete={async () => {
          await api.del(`${suppliersApi}/${s.id}`);
          await refresh();
          toast(t("Supplier deactivated successfully."));
        }}
      />
      <Card title={t("Supplier Details")}>
        <Facts
          items={[
            [t("Code"), <Name key="code">{s.code}</Name>],
            [t("Status"), <ActiveBadge key="status" active={s.is_active} />],
            [t("Contact Person"), <Name key="cp">{s.contact_person}</Name>],
            [t("Email"), <Name key="email">{s.email}</Name>],
            [t("Phone"), <Name key="phone">{s.phone}</Name>],
            [t("Website"), <Name key="web">{s.website}</Name>],
            [t("Tax ID"), <Name key="tax">{s.tax_id}</Name>],
            [t("Payment Terms"), <Name key="terms">{s.payment_terms}</Name>],
            [t("Currency"), <Name key="cur">{s.currency_code}</Name>],
          ]}
        />
        {s.description && <p><Name>{s.description}</Name></p>}
        {s.address && <p><Name>{s.address}</Name></p>}
        {s.notes && <p className="muted"><Name>{s.notes}</Name></p>}
      </Card>
      <Card title={t("Stock Items from this Supplier")} actions={<span className="muted">{t("{count} entries", { count: rows.length })}</span>}>
        {rows.length === 0 && <p className="muted">{t("No stock items associated with this supplier.")}</p>}
        {rows.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Item")}</th>
                  <th scope="col">{t("Supplier SKU")}</th>
                  <th scope="col" className="end">{t("Unit Cost")}</th>
                  <th scope="col" className="end">{t("MOQ")}</th>
                  <th scope="col">{t("Lead Time")}</th>
                  <th scope="col">{t("Preferred")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.id}>
                    <td data-label={t("Item")}>
                      <Link to={`/inventory/items/${row.stock_item_id}`}>
                        <Name>{`${row.stock_item?.name ?? ""} (${row.stock_item?.sku ?? ""})`}</Name>
                      </Link>
                    </td>
                    <td data-label={t("Supplier SKU")}><Name>{row.supplier_sku}</Name></td>
                    <td data-label={t("Unit Cost")} className="end"><Money value={row.unit_cost} currency={row.currency_code} /></td>
                    <td data-label={t("MOQ")} className="end"><Num value={row.minimum_order_quantity ?? 0} /></td>
                    <td data-label={t("Lead Time")}>{row.lead_time_days !== null ? t("{count} days", { count: row.lead_time_days }) : "—"}</td>
                    <td data-label={t("Preferred")}>{row.is_preferred ? t("Yes") : "—"}</td>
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
