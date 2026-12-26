import { useQuery } from "@tanstack/react-query";
import { api, Card, Grid, LinkButton, Loading, Money, Num, PageHead, Stack, StatTile, t } from "../../kit";
import { StockNav, reportsApi } from "./parts.tsx";
import type { Dashboard } from "./types/index.ts";

export default function ReportsPage() {
  const query = useQuery({ queryKey: ["stock", "dashboard"], queryFn: () => api.get<Dashboard>(`${reportsApi}/dashboard`) });
  const data = query.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Inventory Reports")} sub={t("Inventory analytics and reporting")} back={{ to: "/inventory", label: t("Stock Items") }} />
      <StockNav />
      {query.isPending && <Loading />}
      {data && (
        <Grid min={12}>
          <StatTile label={t("Total Items")} value={<Num value={data.total_items} />} />
          <StatTile label={t("Total Warehouses")} value={<Num value={data.total_warehouses} />} />
          <StatTile label={t("Total Inventory Value")} value={<Money value={data.total_value} currency={data.currency} />} />
          <StatTile tone={data.low_stock_count > 0 ? "bad" : "good"} label={t("Low Stock Items")} value={<Num value={data.low_stock_count} />} />
        </Grid>
      )}
      <Card title={t("Available Reports")}>
        <Grid min={12}>
          <LinkButton to="/inventory/reports/valuation" variant="primary">{t("Stock Valuation")}</LinkButton>
          <LinkButton to="/inventory/reports/movement-history" variant="primary">{t("Movement History")}</LinkButton>
          <LinkButton to="/inventory/reports/turnover" variant="primary">{t("Turnover Analysis")}</LinkButton>
          <LinkButton to="/inventory/reports/low-stock" variant="primary">{t("Low Stock Report")}</LinkButton>
        </Grid>
      </Card>
    </Stack>
  );
}
