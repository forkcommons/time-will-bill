// Timesheet day view: the week tabs, the day's entries, Track time, Start/Stop/Edit, and the
// copy buttons (copy yesterday / copy last week, plan line 12).
import { useEffect, useState } from "react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Dialog,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
} from "../../kit";
import { addDays, dayName, hm, NewTaskDialog, overworkLabel, showBudgetWarnings, showNotice, timesheetApi, todayIn, useNow, useTimeZone, weekdayName, type BudgetWarning, type SaveNotice } from "./parts.tsx";
import type { Entry, TaskOption, TimesheetDay as DayView } from "./types/index.ts";

function hmTicking(seconds: number): string {
  return hm(seconds);
}

export default function TimesheetDayPage() {
  const client = useQueryClient();
  const toast = useToast();
  const tz = useTimeZone();
  const [params] = useSearchParams();
  const today = todayIn(tz);
  const date = params.get("date") || today;
  const view = useQuery({
    queryKey: ["timesheet", "day", date],
    queryFn: () => api.get<DayView>(`${timesheetApi}/day`, { date }),
    placeholderData: keepPreviousData,
  });
  const data = view.data;
  const running = Boolean(data?.running_id);
  const now = useNow(running);
  const runningExtra = running && data?.entries.find((e) => e.id === data.running_id) && !data?.entries.find((e) => e.id === data.running_id)?.paused
    ? Math.max(0, Math.floor((now - view.dataUpdatedAt) / 1000))
    : 0;

  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<Entry | null>(null);
  const [projectId, setProjectId] = useState("");
  const [taskId, setTaskId] = useState("");
  const [notes, setNotes] = useState("");
  const [hours, setHours] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [newTaskOpen, setNewTaskOpen] = useState(false);
  const tasks = useQuery({
    queryKey: ["timesheet", "tasks", projectId],
    queryFn: () => api.get<{ tasks: TaskOption[] }>(`${timesheetApi}/projects/${projectId}/tasks`),
    enabled: Boolean(projectId),
    retry: false,
  });

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && dialogOpen) setDialogOpen(false);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [dialogOpen]);

  if (view.isPending) return <Loading />;
  if (view.error || !data) return <ErrorBox error={view.error} retry={() => void view.refetch()} />;

  const label = data.is_today ? `${t("Today")}: ${dayName(data.day)}` : dayName(data.day);
  const entrySeconds = (entry: Entry) => entry.seconds + (entry.id === data.running_id && !entry.paused ? runningExtra : 0);
  const daySeconds = data.day_seconds + (data.running_id ? runningExtra : 0);
  const note = overworkLabel(data.overwork_level, data.is_today ? t("today") : dayName(data.day));

  const projectsByClient = new Map<string, { id: number; name: string; client: string }[]>();
  for (const p of data.projects) {
    const key = p.client_name || t("No client");
    projectsByClient.set(key, [...(projectsByClient.get(key) ?? []), { id: p.id, name: p.name, client: key }]);
  }

  const openNew = () => {
    setEditing(null);
    setProjectId("");
    setTaskId("");
    setNotes("");
    setHours("");
    setError("");
    setDialogOpen(true);
  };

  const openEdit = (entry: Entry) => {
    setEditing(entry);
    setProjectId(entry.project_id ? String(entry.project_id) : "");
    setTaskId(entry.task_id ? String(entry.task_id) : "");
    setNotes(entry.notes ?? "");
    setHours(entry.is_active ? "" : hm(entry.seconds));
    setError("");
    setDialogOpen(true);
  };

  const submit = async () => {
    if (!projectId) {
      setError(t("Choose a project"));
      return;
    }
    setBusy(true);
    setError("");
    try {
      if (editing) {
        const reply = await api.patch<{ overwork_level: string | null; entry: Entry; notice?: SaveNotice | null; warnings?: BudgetWarning[] }>(`${timesheetApi}/entries/${editing.id}`, {
          project_id: Number(projectId),
          task_id: Number(taskId || 0),
          notes,
          hours: editing.is_active ? "" : hours,
        });
        const over = overworkLabel(reply.overwork_level, dayName(reply.entry.work_date));
        toast(over ?? t("Saved."));
        showNotice(toast, reply.notice);
        showBudgetWarnings(toast, reply.warnings);
      } else {
        const reply = await api.post<{ overwork_level?: string | null; running?: boolean; notice?: SaveNotice | null; warnings?: BudgetWarning[] }>(`${timesheetApi}/entries`, {
          project_id: Number(projectId),
          task_id: Number(taskId || 0),
          notes,
          hours,
          date: data.day,
        });
        const over = overworkLabel(reply.overwork_level ?? null, data.is_today ? t("today") : dayName(data.day));
        toast(over ?? (reply.running ? t("Timer started.") : t("Saved.")));
        showNotice(toast, reply.notice);
        showBudgetWarnings(toast, reply.warnings);
      }
      setDialogOpen(false);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["timesheet"] }),
        client.invalidateQueries({ queryKey: ["time-entries"] }),
        client.invalidateQueries({ queryKey: ["timer-status"] }),
        client.invalidateQueries({ queryKey: ["timer-page"] }),
      ]);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const rowAction = async (path: string) => {
    try {
      await api.post(path);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["timesheet"] }),
        client.invalidateQueries({ queryKey: ["timer-status"] }),
        client.invalidateQueries({ queryKey: ["timer-page"] }),
      ]);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const copy = async (source: "yesterday" | "last_week") => {
    try {
      const reply = await api.post<{ message: string }>(`${timesheetApi}/copy`, { date: data.day, source });
      toast(reply.message);
      await client.invalidateQueries({ queryKey: ["timesheet"] });
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const canStart = data.is_today && !editing;
  const submitLabel = editing ? t("Save entry") : !hours.trim() && data.is_today ? t("Start timer") : t("Save entry");

  return (
    <Stack gap="large">
      <PageHead
        title={t("Timesheet")}
        sub={label}
        actions={
          <>
            <div className="tabs" role="group" aria-label={t("View")}>
              <Link to={`/timesheet?date=${data.day}`} className="btn quiet small" aria-current="page">{t("Day")}</Link>
              <Link to={`/timesheet/week?date=${data.day}`} className="btn quiet small">{t("Week")}</Link>
            </div>
            <LinkButton to="/timer/manual">{t("Log Time")}</LinkButton>
          </>
        }
      />

      <Card>
        <Stack>
          <Row between>
            <Row>
              <LinkButton to={`/timesheet?date=${addDays(data.day, -1)}`} small>{t("Previous day")}</LinkButton>
              <LinkButton to={`/timesheet?date=${addDays(data.day, 1)}`} small>{t("Next day")}</LinkButton>
              {!data.is_today && (
                <LinkButton to={`/timesheet?date=${today}`} small>{t("Back to today")}</LinkButton>
              )}
              <Button variant="primary" onClick={openNew}>{t("Track time")}</Button>
            </Row>
            <Row>
              <Button small onClick={() => void copy("yesterday")}>{t("Copy yesterday")}</Button>
              <Button small onClick={() => void copy("last_week")}>{t("Copy last week")}</Button>
            </Row>
          </Row>

          <nav aria-label={t("Days of the week")}>
            <div className="table-wrap">
              <div className="row" style={{ flexWrap: "nowrap", minInlineSize: "42rem" }}>
                <Link to={`/timesheet?date=${addDays(data.tabs[0]!.day, -7)}`} className="link-btn" aria-label={t("Previous week")}>
                  «
                </Link>
                {data.tabs.map((tab) => (
                  <Link
                    key={tab.day}
                    to={`/timesheet?date=${tab.day}`}
                    className="btn quiet small"
                    aria-current={tab.day === data.day ? "date" : undefined}
                    style={tab.day === data.day ? { fontWeight: 800 } : undefined}
                  >
                    <span>
                      {weekdayName(tab.day)}
                      <br />
                      <span className="num" data-fmt="">{tab.total}</span>
                    </span>
                  </Link>
                ))}
                <Link to={`/timesheet?date=${addDays(data.tabs[6]!.day, 7)}`} className="link-btn" aria-label={t("Next week")}>
                  »
                </Link>
                <span className="grow" />
                <span className="muted" style={{ whiteSpace: "nowrap" }}>
                  {t("Week total")}: <strong className="num" data-fmt="">{hm(data.week_seconds + (data.running_id ? runningExtra : 0))}</strong>
                </span>
              </div>
            </div>
          </nav>

          <section aria-label={t("Entries")}>
            {data.entries.length === 0 ? (
              <div className="empty">
                <p>{t("No time tracked for this day.")}</p>
                <Button variant="primary" onClick={openNew}>{t("Track time")}</Button>
              </div>
            ) : (
              <Stack gap="small">
                {data.entries.map((entry) => (
                  <div key={entry.id} className="row between" data-entry-id={entry.id}>
                    <div className="grow">
                      <div>
                        <strong><span data-raw="">{entry.project || t("No project")}</span></strong>
                        {entry.client && <span className="muted"> · <span data-raw="">{entry.client}</span></span>}
                        {entry.is_active && <> <Badge tone="warn">{entry.paused ? t("Paused") : t("Running")}</Badge></>}
                      </div>
                      {entry.task && <div><span data-raw="">{entry.task}</span></div>}
                      {entry.notes && <div className="muted"><span data-raw="">{entry.notes}</span></div>}
                    </div>
                    <strong className="num" data-fmt="">{hmTicking(entrySeconds(entry))}</strong>
                    <Row>
                      {entry.is_active ? (
                        <Button small variant="danger" onClick={() => void rowAction(`${timesheetApi}/stop`)}>{t("Stop")}</Button>
                      ) : (
                        data.is_today && entry.project_id && (
                          <Button small onClick={() => void rowAction(`${timesheetApi}/entries/${entry.id}/start`)}>{t("Start")}</Button>
                        )
                      )}
                      <Button small onClick={() => openEdit(entry)}>{t("Edit")}</Button>
                    </Row>
                  </div>
                ))}
              </Stack>
            )}
          </section>

          <Row between>
            <Button onClick={openNew}>{t("Track time")}</Button>
            <Row>
              {data.overwork_level === "long_day" && <Badge tone="bad">{t("Long day")}</Badge>}
              {data.overwork_level === "overtime" && <Badge tone="warn">{t("Overtime")}</Badge>}
              <span className="muted">{t("Total:")}</span>
              <strong className="num" data-fmt="" data-day-total="">{hm(daySeconds)}</strong>
            </Row>
          </Row>
          {note && <p className="muted">{note}</p>}
        </Stack>
      </Card>

      <Dialog
        open={dialogOpen}
        title={editing ? t("Edit entry") : t("New time entry")}
        onClose={() => setDialogOpen(false)}
        actions={
          <>
            {editing && (
              <Button variant="danger" onClick={() => setDeleteOpen(true)}>{t("Delete")}</Button>
            )}
            <Button onClick={() => setDialogOpen(false)}>{t("Cancel")}</Button>
            <Button variant="primary" disabled={busy} onClick={() => void submit()}>{submitLabel}</Button>
          </>
        }
      >
        <Stack gap="small">
          <p className="muted">{dayName(data.day)}</p>
          {error && <p className="field-error" role="alert">{error}</p>}
          <label className="field">
            <span>{t("Project")}</span>
            <select value={projectId} onChange={(e) => { setProjectId(e.target.value); setTaskId(""); }} required>
              <option value="">{t("Choose a project")}</option>
              {[...projectsByClient.entries()].map(([group, list]) => (
                <optgroup key={group} label={group}>
                  {list.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </optgroup>
              ))}
            </select>
          </label>
          <label className="field">
            <span>{t("Task")}</span>
            <select value={taskId} onChange={(e) => setTaskId(e.target.value)} disabled={!projectId}>
              <option value="">{t("No task")}</option>
              {(tasks.data?.tasks ?? []).map((task) => <option key={task.id} value={task.id}>{task.name}</option>)}
            </select>
          </label>
          <div>
            <Button small disabled={!projectId} title={projectId ? undefined : t("Choose a project first")} onClick={() => setNewTaskOpen(true)}>{t("+ New task")}</Button>
          </div>
          <label className="field">
            <span>{t("Notes")}</span>
            <textarea rows={3} value={notes} onChange={(e) => setNotes(e.target.value)} />
          </label>
          <label className="field">
            <span>{t("Hours")}</span>
            <input
              type="text"
              inputMode="decimal"
              autoComplete="off"
              placeholder="0:00"
              value={hours}
              disabled={Boolean(editing?.is_active)}
              onChange={(e) => setHours(e.target.value)}
            />
            <span className="help">
              {editing?.is_active
                ? t("The timer is running. Stop it to change the hours.")
                : canStart
                  ? t("Leave hours empty to start a timer. Enter 1:30, 1.5 or 90m to save the entry.")
                  : t("Enter 1:30, 1.5 or 90m.")}
            </span>
          </label>
        </Stack>
      </Dialog>

      <NewTaskDialog
        open={newTaskOpen}
        projectId={projectId ? Number(projectId) : null}
        onClose={() => setNewTaskOpen(false)}
        onCreated={(task) => {
          setTaskId(String(task.id));
          void client.invalidateQueries({ queryKey: ["timesheet", "tasks", projectId] });
        }}
      />

      <ConfirmDelete
        open={deleteOpen}
        title={t("Delete entry")}
        lost={t("This time entry will be removed from the timesheet.")}
        onClose={() => setDeleteOpen(false)}
        onDelete={async () => {
          if (!editing) return;
          try {
            await api.del(`${timesheetApi}/entries/${editing.id}`);
            setDeleteOpen(false);
            setDialogOpen(false);
            toast(t("Entry deleted."));
            await client.invalidateQueries({ queryKey: ["timesheet"] });
          } catch (e) {
            setError((e as Error).message);
          }
        }}
      />
    </Stack>
  );
}
