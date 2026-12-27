// The timer page: the running timer, starting a timer, favourite and recent projects, templates
// and the focus (Pomodoro) panel.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import {
  api,
  Button,
  Card,
  Data,
  DateText,
  Dialog,
  ErrorBox,
  Facts,
  Form,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  StatTile,
  t,
  useToast,
  type Field,
} from "../../kit";
import { AiSuggestions, clock, invalidateTimer, localParts, showBudgetWarnings, showNotice, useNow, useTimeZone, type AiSuggestion, type BudgetWarning, type SaveNotice } from "./parts.tsx";
import type { Entry, FocusSession, TaskOption, TimerPage } from "./types/index.ts";

interface PageData extends TimerPage {
  status: {
    active: boolean;
    timer?: { id: number; project_name?: string | null; task_name?: string | null; client_name?: string | null; start_time: string; current_duration?: number; paused?: boolean; break_seconds?: number; break_formatted?: string; notes?: string | null; entry?: Entry } | null;
  };
}

function bigClock(seconds: number): string {
  return clock(seconds);
}

export default function TimerPage() {
  const client = useQueryClient();
  const toast = useToast();
  const tz = useTimeZone();
  const page = useQuery({ queryKey: ["timer-page"], queryFn: () => api.get<PageData>("/api/v1/timer/page") });
  const data = page.data;
  const timer = data?.status.timer ?? null;
  const paused = Boolean(timer?.paused);
  const now = useNow(Boolean(timer) && !paused);
  const [editingStart, setEditingStart] = useState(false);
  const [startDate, setStartDate] = useState("");
  const [startTime, setStartTime] = useState("");
  const [selectedClient, setSelectedClient] = useState("");
  const [selectedProject, setSelectedProject] = useState("");
  const [picked, setPicked] = useState<AiSuggestion | null>(null);
  const [pickCount, setPickCount] = useState(0);
  const [focusProject, setFocusProject] = useState("");
  const [interruptOpen, setInterruptOpen] = useState(false);
  const [interruptReason, setInterruptReason] = useState("");
  const [finishOpen, setFinishOpen] = useState(false);
  const [finishNotes, setFinishNotes] = useState("");
  const [favouriteToAdd, setFavouriteToAdd] = useState("");
  const tasks = useQuery({
    queryKey: ["timesheet", "tasks", selectedProject],
    queryFn: () => api.get<{ tasks: TaskOption[] }>(`/api/v1/timesheet/projects/${selectedProject}/tasks`),
    enabled: Boolean(selectedProject),
    retry: false,
  });

  const refresh = async () => {
    await invalidateTimer(client);
    await page.refetch();
  };

  if (page.isPending) return <Loading />;
  if (page.error || !data) return <ErrorBox error={page.error} retry={() => void page.refetch()} />;

  const baseSeconds = timer ? timer.current_duration ?? 0 : 0;
  const elapsed = timer && !paused ? baseSeconds + Math.max(0, Math.floor((now - page.dataUpdatedAt) / 1000)) : baseSeconds;
  const activeTasks = data.tasks;
  const projectsForClient = selectedClient ? data.projects.filter((p) => String(p.client_id ?? "") === selectedClient) : data.projects;
  const projectOptions = projectsForClient.map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name }));
  const clientOptions = data.clients.map((c) => ({ value: String(c.id), label: c.name }));
  const taskOptions = (selectedProject ? tasks.data?.tasks ?? [] : []).map((task) => ({ value: String(task.id), label: task.name }));

  const startFields: Field[] = [
    { name: "client_id", label: t("Client"), type: "choice", options: clientOptions },
    { name: "project_id", label: t("Project"), type: "choice", options: projectOptions },
    { name: "task_id", label: t("Task"), type: "choice", options: taskOptions },
    { name: "notes", label: t("Notes"), type: "textarea", maxLength: 5000 },
    { name: "start_date", label: t("Start date"), type: "date", help: t("Leave empty to start now, or enter a past date and time to backdate.") },
    { name: "start_time", label: t("Start time"), type: "time" },
  ];

  const startTimer = async (values: Record<string, unknown>) => {
    const projectId = values.project_id ? Number(values.project_id) : null;
    const clientId = values.client_id ? Number(values.client_id) : null;
    if (!projectId && !clientId) throw new Error(t("Please select either a project or a client"));
    const override = values.start_date && values.start_time ? `${values.start_date}T${values.start_time}` : null;
    if ((values.start_date && !values.start_time) || (!values.start_date && values.start_time)) {
      throw new Error(t("Enter both the start date and the start time, or leave both empty."));
    }
    await api.post("/api/v1/timer/start", {
      project_id: projectId,
      client_id: clientId,
      task_id: values.task_id ? Number(values.task_id) : null,
      notes: values.notes || null,
      start_time_override: override,
    });
    toast(t("Timer started."));
    await refresh();
  };

  const timerAction = async (path: string, body?: unknown) => {
    try {
      const reply = await api.post<{ notice?: SaveNotice | null; warnings?: BudgetWarning[] }>(path, body);
      showNotice(toast, reply?.notice);
      showBudgetWarnings(toast, reply?.warnings);
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const saveStart = async () => {
    if (!startDate || !startTime) {
      toast(t("Enter both the start date and the start time."), { tone: "bad" });
      return;
    }
    await timerAction("/api/v1/timer/set-start", { start_time: `${startDate}T${startTime}` });
    setEditingStart(false);
  };

  const focusAction = async (path: string, body?: unknown) => {
    try {
      await api.post(path, body);
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const activeFocus: FocusSession | null = data.focus.active;
  const favouriteIds = new Set(data.favorites.map((f) => f.project_id));
  const favOptions = data.projects.filter((p) => !favouriteIds.has(p.id)).map((p) => ({ value: String(p.id), label: p.name }));

  return (
    <Stack gap="large">
      <PageHead
        title={t("Timer")}
        sub={t("Track your time with a visual timer")}
        actions={
          <>
            <LinkButton to="/timer/manual">{t("Log Time")}</LinkButton>
            <LinkButton to="/timesheet">{t("Timesheet")}</LinkButton>
          </>
        }
      />
      <ErrorBox error={page.error} retry={() => void page.refetch()} />

      {timer ? (
        <Card title={t("Current timer")}>
          <Stack>
            <Row between>
              <div>
                <div className="stat-value" data-fmt="">{timer.paused ? clock(elapsed) : bigClock(elapsed)}</div>
                <p>
                  <strong>
                    <Data>{timer.project_name || timer.client_name || t("No project")}</Data>
                  </strong>
                  {timer.task_name && <> · <Data>{timer.task_name}</Data></>}
                </p>
                {timer.notes && <p className="muted"><Data>{timer.notes}</Data></p>}
              </div>
              <Stack gap="small">
                <Row>
                  {timer.paused ? (
                    <Button variant="primary" onClick={() => void timerAction("/api/v1/timer/resume")}>{t("Resume")}</Button>
                  ) : (
                    <Button variant="primary" onClick={() => void timerAction("/api/v1/timer/pause")}>{t("Pause")}</Button>
                  )}
                  <Button variant="danger" onClick={() => void timerAction("/api/v1/timer/stop")}>{t("Stop Timer")}</Button>
                </Row>
                <Row>
                  <Button small onClick={() => void timerAction("/api/v1/timer/adjust", { delta_minutes: 15 })}>{t("Add 15 minutes")}</Button>
                  <Button small onClick={() => void timerAction("/api/v1/timer/adjust", { delta_minutes: -15 })}>{t("Take away 15 minutes")}</Button>
                </Row>
              </Stack>
            </Row>
            <Facts
              items={[
                [t("Started"), <DateText value={timer.start_time} />],
                [t("Break"), <span data-fmt="">{timer.break_formatted ?? clock(timer.break_seconds ?? 0)}</span>],
                [t("Status"), timer.paused ? t("Paused") : t("Running")],
              ]}
            />
            {editingStart ? (
              <Row>
                <label className="field">
                  <span>{t("Start date")}</span>
                  <input type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} />
                </label>
                <label className="field">
                  <span>{t("Start time")}</span>
                  <input type="time" value={startTime} onChange={(e) => setStartTime(e.target.value)} />
                </label>
                <Button variant="primary" onClick={() => void saveStart()}>{t("Save")}</Button>
                <Button onClick={() => setEditingStart(false)}>{t("Cancel")}</Button>
              </Row>
            ) : (
              <div>
                <Button
                  small
                  onClick={() => {
                    const parts = localParts(timer.start_time, tz);
                    setStartDate(parts.date);
                    setStartTime(parts.time);
                    setEditingStart(true);
                  }}
                >
                  {t("Edit start time")}
                </Button>
              </div>
            )}
          </Stack>
        </Card>
      ) : (
        <Card title={t("No active timer")}>
          <p className="muted">{t("No active timer. Start one below!")}</p>
        </Card>
      )}

      <AiSuggestions
        onPick={(suggestion) => {
          setPicked(suggestion);
          setPickCount((n) => n + 1);
          const project = suggestion.project_id ? data.projects.find((p) => p.id === suggestion.project_id) : undefined;
          setSelectedClient(project?.client_id ? String(project.client_id) : "");
          setSelectedProject(suggestion.project_id ? String(suggestion.project_id) : "");
        }}
      />
      <Grid>
        <Card title={t("Start New Timer")}>
          <Form
            key={`${timer ? `running-${timer.id}` : "idle"}-${pickCount}`}
            fields={startFields}
            values={{
              client_id: selectedClient,
              project_id: selectedProject,
              ...(picked ? { task_id: picked.task_id ? String(picked.task_id) : "", notes: picked.notes, start_date: "", start_time: "" } : {}),
            }}
            submitLabel={t("Start Timer")}
            onChange={(values) => {
              const nextClient = String(values.client_id ?? "");
              const nextProject = String(values.project_id ?? "");
              if (nextClient !== selectedClient) {
                setSelectedClient(nextClient);
                if (selectedProject && nextClient) {
                  const chosen = data.projects.find((p) => String(p.id) === selectedProject);
                  if (chosen && String(chosen.client_id ?? "") !== nextClient) setSelectedProject("");
                }
              }
              if (nextProject !== selectedProject) setSelectedProject(nextProject);
            }}
            onSubmit={startTimer}
          />
        </Card>

        <Stack gap="large">
          <Card title={t("Templates")}>
            {data.templates.length ? (
              <Stack gap="small">
                {data.templates.map((tpl) => (
                  <Row key={tpl.id} between>
                    <span>
                      <strong><Data>{tpl.name}</Data></strong>
                      {tpl.project_name && <span className="muted"> · <Data>{tpl.project_name}</Data></span>}
                      {tpl.task_name && <span className="muted"> · <Data>{tpl.task_name}</Data></span>}
                    </span>
                    <Button small variant="primary" onClick={() => void timerAction("/api/v1/timer/start", { template_id: tpl.id })}>
                      {t("Start Timer")}
                    </Button>
                  </Row>
                ))}
              </Stack>
            ) : (
              <p className="muted">{t("No templates yet.")}</p>
            )}
          </Card>

          <Card title={t("Recent Projects")}>
            {data.recent_projects.length ? (
              <Stack gap="small">
                {data.recent_projects.map((p) => (
                  <Row key={p.id} between>
                    <span>
                      <strong><Data>{p.name}</Data></strong>
                      {p.client_name && <span className="muted"> · <Data>{p.client_name}</Data></span>}
                    </span>
                    <Button small onClick={() => void timerAction("/api/v1/timer/start", { project_id: p.id })}>{t("Start Timer")}</Button>
                  </Row>
                ))}
              </Stack>
            ) : (
              <p className="muted">{t("Projects you log time on appear here.")}</p>
            )}
          </Card>

          <Card title={t("Favourite Projects")}>
            <Stack gap="small">
              {data.favorites.length ? (
                data.favorites.map((fav) => (
                  <Row key={fav.id} between>
                    <strong><Data>{fav.project_name ?? t("Project")}</Data></strong>
                    <Row>
                      <Button small variant="primary" onClick={() => void timerAction("/api/v1/timer/start", { project_id: fav.project_id })}>{t("Start Timer")}</Button>
                      <Button
                        small
                        onClick={async () => {
                          try {
                            await api.del(`/api/v1/users/me/favorites/projects/${fav.project_id}`);
                            await refresh();
                          } catch (e) {
                            toast((e as Error).message, { tone: "bad" });
                          }
                        }}
                      >
                        {t("Remove")}
                      </Button>
                    </Row>
                  </Row>
                ))
              ) : (
                <p className="muted">{t("Add a project you use often for a one-click start.")}</p>
              )}
              {favOptions.length > 0 && (
                <Row>
                  <label className="field">
                    <span>{t("Project")}</span>
                    <select value={favouriteToAdd} onChange={(e) => setFavouriteToAdd(e.target.value)}>
                      <option value="">{t("Choose…")}</option>
                      {favOptions.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
                    </select>
                  </label>
                  <Button
                    small
                    disabled={!favouriteToAdd}
                    title={favouriteToAdd ? undefined : t("Choose a project first")}
                    onClick={async () => {
                      try {
                        await api.post("/api/v1/users/me/favorites/projects", { project_id: Number(favouriteToAdd) });
                        setFavouriteToAdd("");
                        await refresh();
                      } catch (e) {
                        toast((e as Error).message, { tone: "bad" });
                      }
                    }}
                  >
                    {t("Add favourite")}
                  </Button>
                </Row>
              )}
            </Stack>
          </Card>
        </Stack>
      </Grid>

      <Card
        title={t("Focus / Pomodoro")}
        actions={<LinkButton to="/focus" small>{t("Open focus page")}</LinkButton>}
      >
        <Stack>
          <p className="muted">{t("Work in focused cycles with short breaks")}</p>
          {activeFocus ? (
            <Stack gap="small">
              <Facts
                items={[
                  [t("Session"), <span>#{activeFocus.id}</span>],
                  [t("Cycles"), <span data-fmt="">{activeFocus.cycles_completed}</span>],
                  [t("Interrupts"), <span data-fmt="">{activeFocus.interruptions}</span>],
                  [t("Focus length"), <span data-fmt="">{t("{minutes} minutes", { minutes: activeFocus.pomodoro_length })}</span>],
                ]}
              />
              <Row>
                <Button onClick={() => void focusAction(`/api/v1/focus-sessions/${activeFocus.id}/cycle`)}>{t("Complete Cycle")}</Button>
                <Button onClick={() => { setInterruptReason(""); setInterruptOpen(true); }}>{t("Interrupt")}</Button>
                <Button variant="primary" onClick={() => { setFinishNotes(""); setFinishOpen(true); }}>{t("Finish")}</Button>
              </Row>
            </Stack>
          ) : (
            <Row>
              <label className="field">
                <span>{t("Project")}</span>
                <select value={focusProject} onChange={(e) => setFocusProject(e.target.value)}>
                  <option value="">{t("No project")}</option>
                  {data.projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </select>
              </label>
              <Button variant="primary" onClick={() => void focusAction("/api/v1/focus-sessions/start", { project_id: focusProject ? Number(focusProject) : null })}>
                {t("Start Focus")}
              </Button>
            </Row>
          )}
          <Grid min={10}>
            <StatTile label={t("Sessions in 7 days")} value={<span data-fmt="">{data.focus.summary.total_sessions}</span>} />
            <StatTile label={t("Cycles completed")} value={<span data-fmt="">{data.focus.summary.cycles_completed}</span>} />
            <StatTile label={t("Interruptions")} value={<span data-fmt="">{data.focus.summary.interruptions}</span>} />
            <StatTile label={t("Focus minutes")} value={<span data-fmt="">{data.focus.summary.total_minutes}</span>} />
          </Grid>
        </Stack>
      </Card>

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
                if (!activeFocus) return;
                await focusAction(`/api/v1/focus-sessions/${activeFocus.id}/interrupt`, { reason: interruptReason || null });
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
          <textarea rows={2} value={interruptReason} onChange={(e) => setInterruptReason(e.target.value)} />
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
                if (!activeFocus) return;
                await focusAction("/api/v1/focus-sessions/finish", { session_id: activeFocus.id, notes: finishNotes || null });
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
          <textarea rows={2} value={finishNotes} onChange={(e) => setFinishNotes(e.target.value)} />
        </label>
      </Dialog>

      {timer && activeTasks.length > 0 && (
        <p className="muted">
          {t("Tasks on the running project")}: {activeTasks.map((task) => task.name).join(", ")}
        </p>
      )}
      <p className="muted">
        <Link to="/time-entries">{t("All time entries")}</Link>
      </p>
    </Stack>
  );
}
