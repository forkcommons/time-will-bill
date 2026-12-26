import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Button, Card, DateText, EmptyState, ErrorBox, Facts, Hours, Loading, PageHead, Row, Stack, t,
} from "../../kit";
import { useProject } from "./parts.tsx";
import type { EntriesOverview } from "./types/index.ts";

export default function ProjectEntries() {
  const { id = "" } = useParams();
  const detail = useProject();
  const [start, setStart] = useState("");
  const [end, setEnd] = useState("");
  const [applied, setApplied] = useState({ start: "", end: "" });
  const overview = useQuery({
    queryKey: ["projects", "entries", id, applied.start, applied.end],
    queryFn: () =>
      api.get<EntriesOverview>(`/api/v1/projects/${id}/time-entries-overview`, {
        start_date: applied.start || undefined,
        end_date: applied.end || undefined,
      }),
  });
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;
  return (
    <Stack gap="large">
      <PageHead title={t("Entries Overview")} sub={<span data-raw="">{project.name}</span>} back={{ to: `/projects/${id}`, label: t("Project") }} />
      <Card>
        <Row>
          <label className="filter">
            <span>{t("From")}</span>
            <input type="date" value={start} onChange={(e) => setStart(e.target.value)} />
          </label>
          <label className="filter">
            <span>{t("To")}</span>
            <input type="date" value={end} onChange={(e) => setEnd(e.target.value)} />
          </label>
          <Button onClick={() => setApplied({ start, end })}>{t("Filter")}</Button>
          <Button variant="quiet" onClick={() => { setStart(""); setEnd(""); setApplied({ start: "", end: "" }); }}>{t("Clear")}</Button>
        </Row>
      </Card>
      <ErrorBox error={overview.error} />
      {overview.isPending && <Loading />}
      {overview.data && (
        <>
          <Facts
            items={[
              [t("Entries"), <span data-fmt="">{overview.data.total_entries}</span>],
              [t("Total Hours"), <Hours hours={overview.data.total_hours} />],
            ]}
          />
          {!overview.data.groups.length ? (
            <Card><EmptyState title={t("No time entries yet")} text={t("Time logged on this project appears here.")} /></Card>
          ) : (
            overview.data.groups.map((group) => (
              <Card key={group.date} title={t("Day")} actions={<Hours hours={group.total_hours} />}>
                <p className="muted"><DateText value={group.date} weekday /></p>
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Person")}</th>
                      <th scope="col">{t("Start")}</th>
                      <th scope="col">{t("Task")}</th>
                      <th scope="col">{t("Notes")}</th>
                      <th scope="col" className="end">{t("Duration")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {group.entries.map((entry) => (
                      <tr key={entry.id}>
                        <td data-label={t("Person")} data-raw="">{entry.user_name ?? "—"}</td>
                        <td data-label={t("Start")}><DateText value={entry.start_time} /></td>
                        <td data-label={t("Task")} data-raw="">{entry.task_name ?? ""}</td>
                        <td data-label={t("Notes")} data-raw="">{entry.notes ?? ""}</td>
                        <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </Card>
            ))
          )}
        </>
      )}
    </Stack>
  );
}
