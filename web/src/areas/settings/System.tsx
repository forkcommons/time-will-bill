import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, Data, DateText, ErrorBox, Facts, Grid, Loading, Num, PageHead, Row, Stack, StatTile, t, useMe, useToast } from "../../kit";
import type { FailedEvent, JobInfo, Logs, SystemInfo, SystemStatus, VersionCheck } from "./types/index.ts";

function VersionCard() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({
    queryKey: ["version-check"],
    queryFn: () => api.get<VersionCheck>("/api/version/check"),
    enabled: me.user.is_admin,
  });
  if (!q.data?.update_available) return null;
  const version = q.data;
  const dismiss = async () => {
    if (!version.latest_version) return;
    await api.post("/api/version/dismiss", { latest_version: version.latest_version });
    await client.invalidateQueries({ queryKey: ["version-check"] });
    toast(t("The update note is hidden for you."));
  };
  return (
    <Card title={t("A newer version is ready")}>
      <Stack>
        <Facts
          items={[
            [t("Current version"), <Data>{version.current_version}</Data>],
            [t("Latest version"), <Data>{version.latest_version ?? "—"}</Data>],
            ...(version.published_at ? [[t("Published"), <DateText value={version.published_at} />] as [string, ReactNode]] : []),
          ]}
        />
        {version.release_notes && (
          <pre data-raw="" style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", margin: 0 }}>{version.release_notes}</pre>
        )}
        <Row>
          {version.release_url && (
            <a className="btn" href={version.release_url} target="_blank" rel="noreferrer">{t("Release page")}</a>
          )}
          <Button small onClick={() => void dismiss()}>{t("Hide for me")}</Button>
        </Row>
      </Stack>
    </Card>
  );
}

function JobsCard({ jobs }: { jobs: JobInfo[] }) {
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const canRun = me.user.is_admin || me.permissions.includes("manage_settings");
  const [running, setRunning] = useState("");
  const run = async (name: string) => {
    setRunning(name);
    try {
      await api.post(`/api/v1/system/jobs/${encodeURIComponent(name)}/run`, {});
      await client.invalidateQueries({ queryKey: ["system"] });
      toast(t("The job ran."));
    } catch (problem) {
      toast((problem as Error).message, { tone: "bad" });
    } finally {
      setRunning("");
    }
  };
  return (
    <Card title={t("Jobs")}>
      <table className="cards">
        <thead>
          <tr>
            <th scope="col">{t("Job")}</th>
            <th scope="col">{t("Schedule")}</th>
            <th scope="col">{t("Last run")}</th>
            <th scope="col">{t("Result")}</th>
            <th scope="col" className="end">{t("Action")}</th>
          </tr>
        </thead>
        <tbody>
          {jobs.map((job) => (
            <tr key={job.name}>
              <td data-label={t("Job")}><Data>{job.name}</Data></td>
              <td data-label={t("Schedule")}><Data>{job.schedule || "—"}</Data></td>
              <td data-label={t("Last run")}><DateText value={job.last_finished_at ?? job.last_started_at} /></td>
              <td data-label={t("Result")}>
                {job.ok === null || job.ok === undefined
                  ? <span className="muted">{t("Never ran")}</span>
                  : <Badge tone={job.ok ? "good" : "bad"}>{job.ok ? t("OK") : t("Failed")}</Badge>}
                {job.error && <p className="muted"><Data>{job.error}</Data></p>}
              </td>
              <td data-label={t("Action")} className="end">
                <Button small disabled={!canRun || running === job.name} onClick={() => void run(job.name)} aria-label={`${t("Run now")} ${job.name}`}>
                  {t("Run now")}
                </Button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Card>
  );
}

function SystemStatusCard() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const [retrying, setRetrying] = useState(0);
  const q = useQuery({
    queryKey: ["system-status"],
    queryFn: () => api.get<SystemStatus>("/api/v1/system/status"),
    enabled: me.user.is_admin,
  });
  if (!me.user.is_admin) return null;
  const retry = async (event: FailedEvent) => {
    setRetrying(event.id);
    try {
      await api.post(`/api/v1/system/events/${event.id}/retry`, {});
      await Promise.all([
        client.invalidateQueries({ queryKey: ["system-status"] }),
        client.invalidateQueries({ queryKey: ["system"] }),
      ]);
      toast(t("The event is ready to try again."));
    } catch (problem) {
      toast((problem as Error).message, { tone: "bad" });
    } finally {
      setRetrying(0);
    }
  };
  const warnings = q.data?.warnings ?? [];
  const failed = q.data?.failed_events ?? [];
  return (
    <Card title={t("Problems and failed events")}>
      <ErrorBox error={q.error} retry={() => void q.refetch()} />
      {q.isPending && <Loading />}
      {q.data && warnings.length === 0 && failed.length === 0 && (
        <p className="muted">{t("No problems found.")}</p>
      )}
      {warnings.length > 0 && (
        <Stack gap="small">
          <h3>{t("Warnings")}</h3>
          <ul>{warnings.map((warning, index) => <li key={index}>{warning}</li>)}</ul>
        </Stack>
      )}
      {failed.length > 0 && (
        <Stack gap="small">
          <h3>{t("Events that were given up")}</h3>
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Event")}</th>
                <th scope="col">{t("Listener")}</th>
                <th scope="col">{t("Error")}</th>
                <th scope="col">{t("When")}</th>
                <th scope="col" className="end">{t("Action")}</th>
              </tr>
            </thead>
            <tbody>
              {failed.map((event) => (
                <tr key={`${event.id}-${event.listener}`}>
                  <td data-label={t("Event")}><Data>{event.name}</Data></td>
                  <td data-label={t("Listener")}><Data>{event.listener}</Data></td>
                  <td data-label={t("Error")}><Data>{event.error ?? "—"}</Data></td>
                  <td data-label={t("When")}><DateText value={event.at} /></td>
                  <td data-label={t("Action")} className="end">
                    <Button small disabled={retrying === event.id} onClick={() => void retry(event)} aria-label={`${t("Try again")} ${event.name}`}>
                      {t("Try again")}
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Stack>
      )}
    </Card>
  );
}

export default function System() {
  const q = useQuery({ queryKey: ["system"], queryFn: () => api.get<SystemInfo>("/api/v1/system") });
  const logs = useQuery({ queryKey: ["system-logs"], queryFn: () => api.get<Logs>("/api/v1/system/logs", { lines: 200 }) });
  return (
    <Stack gap="large">
      <PageHead title={t("System Information")} sub={t("Version, data folder, health, jobs and the log file.")} />
      <ErrorBox error={q.error ?? logs.error} retry={() => { void q.refetch(); void logs.refetch(); }} />
      {q.isPending && <Loading />}
      {q.data && (
        <>
          <Grid min={11}>
            <StatTile label={t("Total Users")} value={<Num value={q.data.total_users} />} />
            <StatTile label={t("Total Projects")} value={<Num value={q.data.total_projects} />} />
            <StatTile label={t("Total Time Entries")} value={<Num value={q.data.total_entries} />} />
            <StatTile label={t("Active Timers")} value={<Num value={q.data.active_timers} />} />
            <StatTile label={t("Database Size (MB)")} value={<Num value={q.data.database_size_mb} decimals={2} />} />
          </Grid>
          <Card title={t("About this program")}>
            <Facts
              items={[
                [t("Version"), <Data>{q.data.version}</Data>],
                [t("Data folder"), <span data-raw="" style={{ overflowWrap: "anywhere" }}>{q.data.data_folder}</span>],
                [t("Health"), <Badge tone={q.data.health.status === "healthy" ? "good" : "bad"}><Data>{q.data.health.status}</Data></Badge>],
                [t("Database"), <Data>{q.data.health.database}</Data>],
                [t("Disk"), <Data>{q.data.health.disk}</Data>],
              ]}
            />
          </Card>
          <VersionCard />
          <SystemStatusCard />
          <JobsCard jobs={q.data.jobs} />
        </>
      )}
      <Card
        title={t("Log file")}
        actions={<Button small onClick={() => void logs.refetch()}>{t("Refresh")}</Button>}
      >
        {logs.data && (
          <Stack gap="small">
            {logs.data.file && <p className="muted"><Data>{logs.data.file}</Data></p>}
            {logs.data.items.length === 0 && <p className="muted">{t("No log lines yet.")}</p>}
            {logs.data.items.length > 0 && (
              <pre data-raw="" tabIndex={0} style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", maxHeight: "24rem", overflowY: "auto", margin: 0 }}>
                {logs.data.items.join("\n")}
              </pre>
            )}
          </Stack>
        )}
      </Card>
    </Stack>
  );
}
