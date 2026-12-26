import { useQuery } from "@tanstack/react-query";
import { api, Card, ErrorBox, Grid, Hours, Loading, PageHead, Stack, StatTile, t } from "../../kit";
import { FilterCard, REPORTS_API, useAddressFilters } from "./parts.tsx";
import type { Comparison } from "./types/index.ts";

export default function ComparisonPage() {
  const { params, setFilters } = useAddressFilters(["period"]);
  const period = params.period || "month";
  const report = useQuery({
    queryKey: ["reports", "comparison", period],
    queryFn: () => api.get<Comparison>(`${REPORTS_API}/comparison`, { period }),
  });
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Comparison")} sub={t("Compare this period with the period before")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard
        title={t("Period")}
        fields={[
          {
            name: "period",
            label: t("Period"),
            type: "choice",
            options: [
              { value: "month", label: t("This Month vs Last Month") },
              { value: "year", label: t("This Year vs Last Year") },
            ],
          },
        ]}
        params={params}
        defaults={{ period: "month" }}
        onApply={(values) => setFilters(values)}
      />
      <ErrorBox error={report.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <Card title={t("Comparison Results")}>
          <Grid min={10}>
            <StatTile label={t("Current period")} value={<Hours hours={data.current.hours} />} />
            <StatTile label={t("Previous period")} value={<Hours hours={data.previous.hours} />} />
            <StatTile label={t("Change")} value={<span data-fmt="">{data.change}%</span>} />
          </Grid>
        </Card>
      )}
    </Stack>
  );
}
