import { useQuery } from "@tanstack/react-query";
import { api, Card, ErrorBox, Grid, LinkButton, Loading, Money, Num, PageHead, Stack, StatTile, t, useSettings } from "../../kit";
import { dealsApi, PIPELINE_STAGES, stageLabel } from "./parts.tsx";
import type { DealForecast as Forecast } from "./types/index.ts";

export default function DealForecast() {
  const settings = useSettings();
  const query = useQuery({
    queryKey: ["deals", "forecast"],
    queryFn: () => api.get<{ forecast: Forecast }>(`${dealsApi}/forecast`),
  });
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <Loading />;
  const forecast = query.data.forecast;
  const stages = PIPELINE_STAGES.filter((stage) => !stage.startsWith("closed_"));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Deal Forecast")}
        sub={t("Weighted pipeline value by stage")}
        back={{ to: "/deals", label: t("Deals") }}
        actions={<LinkButton to="/deals/pipeline" variant="primary">{t("Pipeline")}</LinkButton>}
      />
      <Grid min={12}>
        <StatTile label={t("Open deals")} value={<Num value={forecast.open_deal_count} />} />
        <StatTile label={t("Open pipeline value")} value={<Money value={forecast.total_open_value} currency={settings.currency} />} />
        <StatTile label={t("Weighted forecast")} value={<Money value={forecast.total_weighted_value} currency={settings.currency} />} tone="info" />
      </Grid>
      <Card title={t("By stage")}>
        <table className="cards">
          <thead>
            <tr>
              <th scope="col">{t("Stage")}</th>
              <th scope="col" className="end">{t("Deals")}</th>
              <th scope="col" className="end">{t("Value")}</th>
              <th scope="col" className="end">{t("Weighted")}</th>
            </tr>
          </thead>
          <tbody>
            {stages.map((stage) => {
              const row = forecast.by_stage[stage];
              return (
                <tr key={stage}>
                  <td data-label={t("Stage")}>{stageLabel(stage)}</td>
                  <td data-label={t("Deals")} className="end"><Num value={row?.count ?? 0} /></td>
                  <td data-label={t("Value")} className="end"><Money value={row?.value ?? 0} currency={settings.currency} /></td>
                  <td data-label={t("Weighted")} className="end"><Money value={row?.weighted_value ?? 0} currency={settings.currency} /></td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </Card>
    </Stack>
  );
}
