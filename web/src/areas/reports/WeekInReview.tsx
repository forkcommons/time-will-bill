import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  DateText,
  ErrorBox,
  Grid,
  Hours,
  Loading,
  Num,
  PageHead,
  Row,
  Stack,
  StatTile,
  t,
} from "../../kit";
import { REPORTS_API } from "./parts.tsx";
import type { WeekInReview } from "./types/index.ts";

export default function WeekInReviewPage() {
  const report = useQuery({
    queryKey: ["reports", "week-in-review"],
    queryFn: () => api.get<WeekInReview>(`${REPORTS_API}/week-in-review`),
  });
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Week in Review")} sub={t("This week's hours, top projects, billable vs non-billable")} back={{ to: "/reports", label: t("Reports") }} />
      <ErrorBox error={report.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <p className="muted">
            {t("Week")} <DateText value={data.week_start} /> – <DateText value={data.week_end} />
          </p>
          <Grid min={10}>
            <StatTile label={t("Total hours")} value={<Hours hours={data.total_hours} />} />
            <StatTile label={t("Billable")} value={<Hours hours={data.billable_hours} />} />
            <StatTile label={t("Non-billable")} value={<Hours hours={data.non_billable_hours} />} />
            <StatTile label={t("Entries")} value={<Num value={data.entry_count} />} />
          </Grid>
          <Card title={t("Top projects this week")}>
            {data.top_projects.length === 0 ? (
              <p className="muted">{t("No time logged this week yet.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col" className="end">{t("Hours")}</th>
                      <th scope="col" className="end">{t("Billable")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.top_projects.map((p) => (
                      <tr key={p.name}>
                        <td data-label={t("Project")}><Data>{p.name}</Data></td>
                        <td data-label={t("Hours")} className="end"><Hours hours={p.hours} /></td>
                        <td data-label={t("Billable")} className="end"><Hours hours={p.billable_hours} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Row>
            <a className="btn quiet" href="/reports">{t("Back to Reports")}</a>
          </Row>
        </>
      )}
    </Stack>
  );
}
