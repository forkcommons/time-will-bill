import { useQuery } from "@tanstack/react-query";
import { api, Card, ErrorBox, Loading, Num, PageHead, Stack, StatTile, t } from "../../kit";
import { leadsApi } from "./parts.tsx";
import type { LeadSourceAnalytics } from "./types/index.ts";

export default function LeadSources() {
  const query = useQuery({
    queryKey: ["leads", "sources"],
    queryFn: () => api.get<LeadSourceAnalytics>(`${leadsApi}/analytics/sources`),
  });
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <Loading />;
  const data = query.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Lead Source Analytics")}
        sub={t("Lead counts and estimated value by source")}
        back={{ to: "/leads", label: t("Leads") }}
      />
      <StatTile label={t("Total Leads")} value={<Num value={data.total_leads} />} />
      <Card title={t("Sources")}>
        {data.sources.length === 0 ? (
          <p className="muted">{t("No leads yet")}</p>
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Source")}</th>
                <th scope="col" className="end">{t("Leads")}</th>
                <th scope="col" className="end">{t("Estimated Value")}</th>
                <th scope="col" className="end">{t("Average Score")}</th>
              </tr>
            </thead>
            <tbody>
              {data.sources.map((row) => (
                <tr key={row.source}>
                  <td data-label={t("Source")}>
                    {row.source === "unknown" ? t("Unknown") : <span data-raw="">{row.source}</span>}
                  </td>
                  <td data-label={t("Leads")} className="end"><Num value={row.count} /></td>
                  <td data-label={t("Estimated Value")} className="end"><Num value={row.estimated_value_total} decimals={2} /></td>
                  <td data-label={t("Average Score")} className="end"><Num value={row.average_score} decimals={1} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
    </Stack>
  );
}
