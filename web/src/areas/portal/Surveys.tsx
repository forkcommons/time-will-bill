import { useQuery } from "@tanstack/react-query";
import { api, Card, Data, DateText, ErrorBox, Grid, Loading, Num, PageHead, Stack, StatTile, t } from "../../kit";
import { PortalNav } from "./parts.tsx";
import type { SurveyAdminReply } from "./types/index.ts";

function triggerLabel(trigger: string): string {
  if (trigger === "invoice_paid") return t("Paid bill");
  if (trigger === "project_close") return t("Closed project");
  return t("Survey");
}

export default function AdminSurveys() {
  const query = useQuery({ queryKey: ["portal", "admin-surveys"], queryFn: () => api.get<SurveyAdminReply>("/api/v1/admin/client-surveys") });
  const data = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Client feedback (NPS)")} sub={t("Survey responses from clients")} />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Responses")} value={<Num value={data.stats.responses} />} />
            <StatTile label={t("Average score")} value={data.stats.avg_score !== null ? <Num value={data.stats.avg_score} decimals={1} /> : "—"} />
            <StatTile label={t("NPS")} value={data.stats.nps !== null ? <Num value={data.stats.nps} /> : "—"} />
          </Grid>
          <Card title={t("Surveys")}>
            {data.surveys.length === 0 ? (
              <p className="muted">{t("No surveys yet.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col">{t("Trigger")}</th>
                      <th scope="col" className="end">{t("Score")}</th>
                      <th scope="col">{t("Comment")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.surveys.map((survey) => (
                      <tr key={survey.id}>
                        <td data-label={t("Date")}><DateText value={survey.responded_at ?? survey.sent_at} /></td>
                        <td data-label={t("Client")}><Data>{survey.client_name ?? String(survey.client_id)}</Data></td>
                        <td data-label={t("Trigger")}>{triggerLabel(survey.trigger)}</td>
                        <td data-label={t("Score")} className="end">
                          {survey.nps_score !== null ? <Num value={survey.nps_score} /> : <span className="muted">{t("Pending")}</span>}
                        </td>
                        <td data-label={t("Comment")}><Data>{survey.comment ?? "—"}</Data></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
