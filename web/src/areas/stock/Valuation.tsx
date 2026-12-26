import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Card, ErrorBox, Facts, Loading, Money, Num, PageHead, Stack, t, withParams } from "../../kit";
import { Name, StockNav, reportsApi, useChoices } from "./parts.tsx";
import type { ValuationReport } from "./types/index.ts";

export default function ValuationPage() {
  const choices = useChoices();
  const [warehouseId, setWarehouseId] = useState("");
  const [category, setCategory] = useState("");
  const [currency, setCurrency] = useState("");
  const params = { warehouse_id: warehouseId, category, currency_code: currency };
  const query = useQuery({
    queryKey: ["stock", "valuation", warehouseId, category, currency],
    queryFn: () => api.get<ValuationReport>(`${reportsApi}/valuation`, params),
  });
  const warehouses = choices.data?.warehouses ?? [];
  const currencies = choices.data?.currencies ?? [];
  const report = query.data;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Stock Valuation Report")}
        sub={t("Inventory value by warehouse and category")}
        back={{ to: "/inventory/reports", label: t("Reports") }}
        actions={
          <a className="btn quiet" href={withParams(`${reportsApi}/valuation/export.csv`, params)} download>
            {t("Export CSV")}
          </a>
        }
      />
      <StockNav />
      <Card>
        <div className="row">
          <label className="filter">
            <span>{t("Warehouse")}</span>
            <select value={warehouseId} onChange={(e) => setWarehouseId(e.target.value)}>
              <option value="">{t("All Warehouses")}</option>
              {warehouses.map((w) => <option key={w.id} value={w.id}>{`${w.code} - ${w.name}`}</option>)}
            </select>
          </label>
          <label className="filter">
            <span>{t("Category")}</span>
            <select value={category} onChange={(e) => setCategory(e.target.value)}>
              <option value="">{t("All Categories")}</option>
              {(choices.data?.categories ?? []).map((c) => <option key={c} value={c}>{c}</option>)}
            </select>
          </label>
          <label className="filter">
            <span>{t("Currency")}</span>
            <select value={currency} onChange={(e) => setCurrency(e.target.value)}>
              <option value="">{t("All Currencies")}</option>
              {currencies.map((c) => <option key={c} value={c}>{c}</option>)}
            </select>
          </label>
        </div>
      </Card>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {report && (
        <>
          <Card title={t("Inventory Valuation")}>
            <p className="row between">
              <strong>{t("Total Value")}</strong>
              <strong><Money value={report.total_value} /></strong>
            </p>
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Warehouse")}</th>
                    <th scope="col">{t("Item")}</th>
                    <th scope="col">{t("SKU")}</th>
                    <th scope="col">{t("Category")}</th>
                    <th scope="col" className="end">{t("Quantity")}</th>
                    <th scope="col" className="end">{t("Unit Cost")}</th>
                    <th scope="col" className="end">{t("Total Value")}</th>
                  </tr>
                </thead>
                <tbody>
                  {report.item_details.length === 0 && (
                    <tr>
                      <td colSpan={7} className="muted">{t("No items found with cost information.")}</td>
                    </tr>
                  )}
                  {report.item_details.map((item) => (
                    <tr key={`${item.item_id}-${item.warehouse_id}`}>
                      <td data-label={t("Warehouse")}><Link to={`/inventory/warehouses/${item.warehouse_id}`}><Name>{item.warehouse_code}</Name></Link></td>
                      <td data-label={t("Item")}><Link to={`/inventory/items/${item.item_id}`}><Name>{item.name}</Name></Link></td>
                      <td data-label={t("SKU")}><Name>{item.sku}</Name></td>
                      <td data-label={t("Category")}><Name>{item.category}</Name></td>
                      <td data-label={t("Quantity")} className="end"><Num value={item.quantity} /></td>
                      <td data-label={t("Unit Cost")} className="end"><Money value={item.cost} currency={item.currency} /></td>
                      <td data-label={t("Total Value")} className="end"><Money value={item.value} currency={item.currency} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Card>
          <Card title={t("By Warehouse")}>
            <Facts items={Object.values(report.by_warehouse).map((w) => [`${w.warehouse_name} (${w.warehouse_code})`, <Money key={w.warehouse_id} value={w.value} currency={w.currency} />])} />
          </Card>
          <Card title={t("By Category")}>
            <Facts items={Object.values(report.by_category).map((c) => [c.category, <Money key={c.category} value={c.value} currency={c.currency} />])} />
          </Card>
        </>
      )}
    </Stack>
  );
}
