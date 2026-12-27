import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import { api, Button, Card, Data, DateText, ErrorBox, Grid, Hours, Loading, Num, PageHead, Row, Stack, t } from "../../kit";
import { PortalNav, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { TimeEntriesReply } from "./types/index.ts";

export default function PortalTimeEntries() {
  const [params, setParams] = useSearchParams();
  const projectId = params.get("project_id") ?? "";
  const dateFrom = params.get("date_from") ?? "";
  const dateTo = params.get("date_to") ?? "";
  const billable = params.get("billable") ?? "";
  const query = useQuery({
    queryKey: ["portal", "time-entries", projectId, dateFrom, dateTo, billable],
    queryFn: () =>
      api.get<TimeEntriesReply>(`${portalApi}/time-entries`, {
        project_id: projectId || undefined,
        date_from: dateFrom || undefined,
        date_to: dateTo || undefined,
        billable: billable || undefined,
      }),
  });
  useLive("time_entry.", () => void query.refetch());
  const change = (key: string, value: string) => {
    setParams(
      (old) => {
        const next = new URLSearchParams(old);
        if (value) next.set(key, value);
        else next.delete(key);
        return next;
      },
      { replace: true },
    );
  };
  const data = query.data;
  const filtered = Boolean(projectId || dateFrom || dateTo || billable);
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Time Entries")} sub={t("Time entries for your projects")} back={{ to: "/client-portal", label: t("Dashboard") }} />
      <Card title={t("Filter")}>
        <Grid min={12}>
          <label className="field">
            <span>{t("Project")}</span>
            <select value={projectId} onChange={(e) => change("project_id", e.target.value)}>
              <option value="">{t("All Projects")}</option>
              {(data?.projects ?? []).map((project) => (
                <option key={project.id} value={project.id}>{project.name}</option>
              ))}
            </select>
          </label>
          <label className="field">
            <span>{t("From Date")}</span>
            <input type="date" value={dateFrom} onChange={(e) => change("date_from", e.target.value)} />
          </label>
          <label className="field">
            <span>{t("To Date")}</span>
            <input type="date" value={dateTo} onChange={(e) => change("date_to", e.target.value)} />
          </label>
          <label className="field">
            <span>{t("Billable")}</span>
            <select value={billable} onChange={(e) => change("billable", e.target.value)}>
              <option value="">{t("All")}</option>
              <option value="1">{t("Billable only")}</option>
              <option value="0">{t("Not billable")}</option>
            </select>
          </label>
        </Grid>
        {filtered && (
          <div style={{ marginTop: "0.5rem" }}>
            <Button small onClick={() => setParams({}, { replace: true })}>{t("Clear Filters")}</Button>
          </div>
        )}
      </Card>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && data.time_entries.length === 0 && (
        <Card>
          <p className="muted">
            {filtered
              ? t("No time entries match your current filters. Try adjusting your filter criteria.")
              : t("There are no time entries available at this time. Time entries will appear here once they are logged for your projects.")}
          </p>
        </Card>
      )}
      {data && data.time_entries.length > 0 && (
        <Card>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Project")}</th>
                  <th scope="col">{t("User")}</th>
                  <th scope="col">{t("Time")}</th>
                  <th scope="col" className="end">{t("Duration")}</th>
                  <th scope="col">{t("Description")}</th>
                </tr>
              </thead>
              <tbody>
                {data.time_entries.map((entry) => (
                  <tr key={entry.id}>
                    <td data-label={t("Date")}><DateText value={entry.work_date} /></td>
                    <td data-label={t("Project")}><Data>{entry.project_name ?? "—"}</Data></td>
                    <td data-label={t("User")}><Data>{entry.user_name ?? "—"}</Data></td>
                    <td data-label={t("Time")}>
                      <DateText value={entry.start_time} />
                      {entry.end_time && <> → <DateText value={entry.end_time} /></>}
                    </td>
                    <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                    <td data-label={t("Description")}><Data>{entry.notes ?? "—"}</Data></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <Row between>
            <span>
              {t("Total entries")}: <Num value={data.total_entries} />
            </span>
            <span>
              {t("Total hours")}: <Hours hours={data.total_hours} />
            </span>
          </Row>
        </Card>
      )}
    </Stack>
  );
}
