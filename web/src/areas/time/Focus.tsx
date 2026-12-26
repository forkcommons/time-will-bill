// Focus (Pomodoro): start a focus session, complete cycles, log interruptions, finish, and the stats.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  DateText,
  Dialog,
  ErrorBox,
  Facts,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  StatTile,
  t,
  useToast,
} from "../../kit";
import { clock, useNow } from "./parts.tsx";
import type { FocusSession, FocusSummary, FormOptions } from "./types/index.ts";

export default function FocusPage() {
  const client = useQueryClient();
  const toast = useToast();
  const active = useQuery({ queryKey: ["focus", "active"], queryFn: () => api.get<{ session: FocusSession | null }>("/api/v1/focus-sessions/active") });
  const summary = useQuery({ queryKey: ["focus", "summary"], queryFn: () => api.get<FocusSummary>("/api/v1/focus-sessions/summary", { days: 7 }) });
  const options = useQuery({ queryKey: ["time-entries", "options"], queryFn: () => api.get<FormOptions>("/api/v1/time-entries/options") });
  const [projectId, setProjectId] = useState("");
  const [interruptOpen, setInterruptOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [finishOpen, setFinishOpen] = useState(false);
  const [notes, setNotes] = useState("");
  const session = active.data?.session ?? null;
  const now = useNow(Boolean(session));

  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["focus"] }),
      client.invalidateQueries({ queryKey: ["timer-status"] }),
      client.invalidateQueries({ queryKey: ["timer-page"] }),
      client.invalidateQueries({ queryKey: ["time-entries"] }),
    ]);
  };

  const act = async (path: string, body?: unknown) => {
    try {
      await api.post(path, body);
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  if (active.isPending) return <Loading />;
  if (active.error) return <ErrorBox error={active.error} retry={() => void active.refetch()} />;

  const elapsed = session ? Math.max(0, Math.floor((now - Date.parse(session.started_at)) / 1000)) : 0;
  const cycleSeconds = session ? session.pomodoro_length * 60 : 0;
  const cycleRemaining = session ? Math.max(0, cycleSeconds - (elapsed % cycleSeconds)) : 0;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Focus")}
        sub={t("Work in focused cycles with short breaks")}
        actions={<LinkButton to="/timer">{t("Timer")}</LinkButton>}
      />
      <Grid>
        <Card title={t("Focus session")}>
          <Stack>
            {session ? (
              <>
                <div className="stat-value" data-fmt="">{clock(cycleRemaining)}</div>
                <p className="muted">{t("Time left in this focus cycle")}</p>
                <Facts
                  items={[
                    [t("Project"), <span data-raw="">{session.project_name ?? t("No project")}</span>],
                    [t("Task"), <span data-raw="">{session.task_name ?? "–"}</span>],
                    [t("Cycles"), <span data-fmt="">{session.cycles_completed}</span>],
                    [t("Interrupts"), <span data-fmt="">{session.interruptions}</span>],
                    [t("Focus length"), <span data-fmt="">{t("{minutes} minutes", { minutes: session.pomodoro_length })}</span>],
                    [t("Started"), <DateText value={session.started_at} />],
                  ]}
                />
                <Row>
                  <Button variant="primary" onClick={() => void act(`/api/v1/focus-sessions/${session.id}/cycle`)}>{t("Complete Cycle")}</Button>
                  <Button onClick={() => { setReason(""); setInterruptOpen(true); }}>{t("Interrupt")}</Button>
                  <Button onClick={() => { setNotes(""); setFinishOpen(true); }}>{t("Finish")}</Button>
                </Row>
              </>
            ) : (
              <Stack>
                <p className="muted">{t("No focus session is running.")}</p>
                <Row>
                  <label className="field">
                    <span>{t("Project")}</span>
                    <select value={projectId} onChange={(e) => setProjectId(e.target.value)}>
                      <option value="">{t("No project")}</option>
                      {(options.data?.projects ?? []).map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                    </select>
                  </label>
                  <Button
                    variant="primary"
                    onClick={() => void act("/api/v1/focus-sessions/start", { project_id: projectId ? Number(projectId) : null })}
                  >
                    {t("Start Focus")}
                  </Button>
                </Row>
              </Stack>
            )}
          </Stack>
        </Card>

        <Card title={t("Focus stats (7 days)")}>
          <Stack>
            <ErrorBox error={summary.error} retry={() => void summary.refetch()} />
            {summary.data && (
              <Grid min={9}>
                <StatTile label={t("Sessions")} value={<span data-fmt="">{summary.data.total_sessions}</span>} />
                <StatTile label={t("Cycles completed")} value={<span data-fmt="">{summary.data.cycles_completed}</span>} />
                <StatTile label={t("Interruptions")} value={<span data-fmt="">{summary.data.interruptions}</span>} />
                <StatTile label={t("Focus minutes")} value={<span data-fmt="">{summary.data.total_minutes}</span>} />
                <StatTile label={t("Average cycles per session")} value={<span data-fmt="">{summary.data.average_cycles_per_session}</span>} />
                <StatTile label={t("Average minutes per session")} value={<span data-fmt="">{summary.data.average_minutes_per_session}</span>} />
              </Grid>
            )}
          </Stack>
        </Card>
      </Grid>

      <Dialog
        open={interruptOpen}
        title={t("Interrupt")}
        onClose={() => setInterruptOpen(false)}
        actions={
          <>
            <Button onClick={() => setInterruptOpen(false)}>{t("Cancel")}</Button>
            <Button
              variant="primary"
              onClick={async () => {
                if (!session) return;
                await act(`/api/v1/focus-sessions/${session.id}/interrupt`, { reason: reason || null });
                setInterruptOpen(false);
              }}
            >
              {t("Save")}
            </Button>
          </>
        }
      >
        <label className="field">
          <span>{t("What interrupted you?")}</span>
          <textarea rows={2} value={reason} onChange={(e) => setReason(e.target.value)} />
        </label>
      </Dialog>

      <Dialog
        open={finishOpen}
        title={t("Finish")}
        onClose={() => setFinishOpen(false)}
        actions={
          <>
            <Button onClick={() => setFinishOpen(false)}>{t("Cancel")}</Button>
            <Button
              variant="primary"
              onClick={async () => {
                if (!session) return;
                await act("/api/v1/focus-sessions/finish", { session_id: session.id, notes: notes || null });
                setFinishOpen(false);
              }}
            >
              {t("Finish")}
            </Button>
          </>
        }
      >
        <label className="field">
          <span>{t("Notes")}</span>
          <textarea rows={2} value={notes} onChange={(e) => setNotes(e.target.value)} />
        </label>
      </Dialog>
    </Stack>
  );
}
