// Timesheet week grid: one row per project and task, seven day cells, add a row, edit a cell,
// remove a row, start a timer on a row, copy last week, undo after a cell is cleared.
import { useEffect, useState } from "react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
} from "../../kit";
import { addDays, dayName, hm, mondayOf, showBudgetWarnings, timesheetApi, todayIn, weekdayName, useTimeZone, NewTaskDialog, type BudgetWarning } from "./parts.tsx";
import type { Entry, TaskOption, TimesheetWeek as WeekView, WeekRow } from "./types/index.ts";

interface PanelTarget {
  row: WeekRow;
  dayIndex: number;
  newEntry: boolean;
}

function EntryEditor({ entry, onDone }: { entry: Entry; onDone: () => Promise<void> }) {
  const toast = useToast();
  const client = useQueryClient();
  const [notes, setNotes] = useState(entry.notes ?? "");
  const [hours, setHours] = useState(hm(entry.seconds));
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setNotes(entry.notes ?? "");
    setHours(hm(entry.seconds));
  }, [entry.id, entry.notes, entry.seconds]);

  const save = async () => {
    setBusy(true);
    try {
      const reply = await api.patch<{ entry: Entry; warnings?: BudgetWarning[] }>(`${timesheetApi}/entries/${entry.id}`, { notes, hours });
      toast(t("Saved."));
      showBudgetWarnings(toast, reply.warnings);
      setNotes(reply.entry.notes ?? "");
      setHours(hm(reply.entry.seconds));
      await onDone();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    try {
      const reply = await api.del<{ deleted: Entry }>(`${timesheetApi}/entries/${entry.id}`);
      const deleted = reply.deleted;
      toast(t("Entry deleted."), {
        undo: async () => {
          try {
            await api.post("/api/v1/time-entries", {
              project_id: deleted.project_id,
              task_id: deleted.task_id,
              start_time: deleted.start_time,
              end_time: deleted.end_time,
              notes: deleted.notes,
              tags: deleted.tags,
              billable: deleted.billable,
              source: "manual",
            });
            await client.invalidateQueries({ queryKey: ["timesheet"] });
          } catch (e) {
            toast((e as Error).message, { tone: "bad" });
          }
        },
      });
      await onDone();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  return (
    <div className="stack" data-entry-id={entry.id}>
      <Row between>
        <strong>
          <span data-raw="">{entry.notes || t("No description")}</span>
          {entry.is_active && <> <Badge tone="warn">{t("Timer running · Stop it in the day view")}</Badge></>}
        </strong>
        <span className="num" data-fmt="">{hm(entry.seconds)}</span>
      </Row>
      <label className="field">
        <span>{t("What did you do?")}</span>
        <textarea
          rows={2}
          value={notes}
          placeholder={t("Clients see this line on the invoice")}
          onChange={(e) => setNotes(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void save();
            } else if (e.key === "Escape") {
              (e.target as HTMLElement).blur();
            }
          }}
        />
      </label>
      <Row>
        <label className="field">
          <span>{t("Hours")}</span>
          <input
            type="text"
            inputMode="decimal"
            value={hours}
            disabled={entry.is_active}
            onChange={(e) => setHours(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                void save();
              } else if (e.key === "Escape") {
                (e.target as HTMLElement).blur();
              }
            }}
          />
        </label>
        {!entry.is_active && (
          <Button small variant="primary" disabled={busy} onClick={() => void save()}>{t("Save")}</Button>
        )}
        <Button small variant="danger" onClick={() => void remove()}>{t("Delete")}</Button>
      </Row>
    </div>
  );
}

function NewEntryForm({ row, day, onDone }: { row: WeekRow; day: string; onDone: () => Promise<void> }) {
  const toast = useToast();
  const [notes, setNotes] = useState("");
  const [hours, setHours] = useState("");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    if (!row.project_id) return;
    setBusy(true);
    try {
      const reply = await api.post<{ warnings?: BudgetWarning[] }>(`${timesheetApi}/entries`, {
        project_id: row.project_id,
        task_id: row.task_id ?? 0,
        date: day,
        notes,
        hours,
      });
      setNotes("");
      setHours("");
      toast(t("Saved."));
      showBudgetWarnings(toast, reply.warnings);
      await onDone();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="stack">
      <label className="field">
        <span>{t("What did you do?")}</span>
        <textarea
          rows={2}
          value={notes}
          placeholder={t("Clients see this line on the invoice")}
          onChange={(e) => setNotes(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void save();
            } else if (e.key === "Escape") {
              (e.target as HTMLElement).blur();
            }
          }}
        />
      </label>
      <Row>
        <label className="field">
          <span>{t("Hours")}</span>
          <input type="text" inputMode="decimal" value={hours} placeholder="0:00" onChange={(e) => setHours(e.target.value)} />
        </label>
        <Button small variant="primary" disabled={busy} onClick={() => void save()}>{t("Save entry")}</Button>
      </Row>
    </div>
  );
}

export default function TimesheetWeekPage() {
  const client = useQueryClient();
  const toast = useToast();
  const tz = useTimeZone();
  const [params] = useSearchParams();
  const today = todayIn(tz);
  const date = params.get("date") || today;
  const view = useQuery({
    queryKey: ["timesheet", "week", date],
    queryFn: () => api.get<WeekView>(`${timesheetApi}/week`, { date }),
    placeholderData: keepPreviousData,
  });
  const data = view.data;
  const [panel, setPanel] = useState<PanelTarget | null>(null);
  const [adding, setAdding] = useState(false);
  const [newTaskOpen, setNewTaskOpen] = useState(false);
  const [addProject, setAddProject] = useState("");
  const [addTask, setAddTask] = useState("");
  const [removeRow, setRemoveRow] = useState<WeekRow | null>(null);
  const tasks = useQuery({
    queryKey: ["timesheet", "tasks", addProject],
    queryFn: () => api.get<{ tasks: TaskOption[] }>(`${timesheetApi}/projects/${addProject}/tasks`),
    enabled: Boolean(addProject),
    retry: false,
  });

  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["timesheet"] }),
      client.invalidateQueries({ queryKey: ["time-entries"] }),
      client.invalidateQueries({ queryKey: ["timer-status"] }),
      client.invalidateQueries({ queryKey: ["timer-page"] }),
    ]);
  };

  if (view.isPending) return <Loading />;
  if (view.error || !data) return <ErrorBox error={view.error} retry={() => void view.refetch()} />;

  const thisWeek = data.monday === mondayOf(today);
  const title = thisWeek ? `${t("This week")}: ${dayName(data.days[0]!)} – ${dayName(data.days[6]!)}` : `${dayName(data.days[0]!)} – ${dayName(data.days[6]!)}`;
  const targetDay = data.days.includes(today) ? today : data.days[0]!;

  const copyLastWeek = async () => {
    try {
      const reply = await api.post<{ message: string }>(`${timesheetApi}/copy`, { date: data.monday, week: true, source: "last_week" });
      toast(reply.message);
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const startOnRow = async (row: WeekRow) => {
    if (!row.project_id) return;
    try {
      await api.post(`${timesheetApi}/entries`, { project_id: row.project_id, task_id: row.task_id ?? 0, date: today, hours: "" });
      toast(t("Timer started."));
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const stopTimer = async () => {
    try {
      await api.post(`${timesheetApi}/stop`);
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const addRow = () => {
    if (!addProject) return;
    const row = data.rows.find((r) => r.project_id === Number(addProject) && (r.task_id ?? 0) === Number(addTask || 0));
    if (row) {
      const dayIndex = data.days.indexOf(targetDay);
      setPanel({ row, dayIndex: dayIndex >= 0 ? dayIndex : 0, newEntry: true });
    } else {
      let dayIndex = data.days.indexOf(targetDay);
      if (dayIndex < 0) dayIndex = 0;
      setPanel({
        row: {
          key: `new-${addProject}`,
          project_id: Number(addProject),
          task_id: addTask ? Number(addTask) : null,
          project: data.projects.find((p) => p.id === Number(addProject))?.name ?? null,
          client: data.projects.find((p) => p.id === Number(addProject))?.client_name ?? null,
          task: (tasks.data?.tasks ?? []).find((task) => task.id === Number(addTask))?.name ?? null,
          editable: true,
          running: false,
          cells: [[], [], [], [], [], [], []],
          seconds: 0,
          total: "0:00",
        },
        dayIndex,
        newEntry: true,
      });
    }
    setAdding(false);
    setAddProject("");
    setAddTask("");
  };

  const selectedEntries = panel ? panel.row.cells[panel.dayIndex] ?? [] : [];
  const panelDay = panel ? data.days[panel.dayIndex] : targetDay;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Timesheet")}
        sub={title}
        actions={
          <>
            <div className="tabs" role="group" aria-label={t("View")}>
              <Link to={`/timesheet?date=${thisWeek ? today : data.monday}`} className="btn quiet small">{t("Day")}</Link>
              <Link to={`/timesheet/week?date=${data.monday}`} className="btn quiet small" aria-current="page">{t("Week")}</Link>
            </div>
            <LinkButton to="/timer/manual">{t("Log Time")}</LinkButton>
          </>
        }
      />

      <Card>
        <Stack>
          <Row between>
            <Row>
              <LinkButton to={`/timesheet/week?date=${addDays(data.monday, -7)}`} small>{t("Previous week")}</LinkButton>
              <LinkButton to={`/timesheet/week?date=${addDays(data.monday, 7)}`} small>{t("Next week")}</LinkButton>
              {!thisWeek && <LinkButton to="/timesheet/week" small>{t("Back to this week")}</LinkButton>}
              <strong>{title}</strong>
            </Row>
            <Row>
              <Button small onClick={() => void copyLastWeek()}>{t("Copy last week")}</Button>
              <Button small onClick={() => setAdding((v) => !v)}>{t("+ Add row")}</Button>
            </Row>
          </Row>

          {adding && (
            <Row>
              <label className="field">
                <span>{t("Project")}</span>
                <select value={addProject} onChange={(e) => { setAddProject(e.target.value); setAddTask(""); }}>
                  <option value="">{t("Choose a project")}</option>
                  {data.projects.map((p) => <option key={p.id} value={p.id}>{p.client_name ? `${p.name} (${p.client_name})` : p.name}</option>)}
                </select>
              </label>
              <label className="field">
                <span>{t("Task")}</span>
                <select value={addTask} onChange={(e) => setAddTask(e.target.value)} disabled={!addProject}>
                  <option value="">{t("No task")}</option>
                  {(tasks.data?.tasks ?? []).map((task) => <option key={task.id} value={task.id}>{task.name}</option>)}
                </select>
              </label>
              <Button small disabled={!addProject} title={addProject ? undefined : t("Choose a project first")} onClick={() => setNewTaskOpen(true)}>{t("+ New task")}</Button>
              <Button variant="primary" disabled={!addProject} title={addProject ? undefined : t("Choose a project first")} onClick={addRow}>{t("Add row")}</Button>
              <Button onClick={() => setAdding(false)}>{t("Cancel")}</Button>
            </Row>
          )}

          <div className="table-wrap">
            <table style={{ minInlineSize: "54rem", borderCollapse: "collapse", inlineSize: "100%" }}>
              <thead>
                <tr>
                  <th scope="col" style={{ textAlign: "start" }}>{t("Project / Task")}</th>
                  {data.days.map((day, i) => (
                    <th key={day} scope="col">
                      {weekdayName(day)} <span className="muted">{day.slice(8)}</span>
                      <br />
                      <span className="num" data-fmt="">{data.day_totals[i]}</span>
                    </th>
                  ))}
                  <th scope="col" className="end">{t("Total")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {data.rows.map((row) => (
                  <tr key={row.key}>
                    <th scope="row" style={{ textAlign: "start" }}>
                      <div><strong><span data-raw="">{row.project || row.client || t("No project")}</span></strong></div>
                      {row.client && row.project && <div className="muted"><span data-raw="">{row.client}</span></div>}
                      {row.task && <div className="muted"><span data-raw="">{row.task}</span></div>}
                      {!row.editable && <Badge tone="neutral">{t("Client only")}</Badge>}
                      {row.running && <Badge tone="warn">{t("Running")}</Badge>}
                    </th>
                    {row.cells.map((cell, i) => {
                      const seconds = cell.reduce((sum, e) => sum + e.seconds, 0);
                      const open = panel && panel.row.key === row.key && panel.dayIndex === i;
                      return (
                        <td key={i}>
                          <button
                            type="button"
                            className="link-btn"
                            title={t("Edit {day}", { day: dayName(data.days[i]!) })}
                            onClick={() => setPanel({ row, dayIndex: i, newEntry: cell.length === 0 })}
                            style={open ? { fontWeight: 800 } : undefined}
                          >
                            <span className="num" data-fmt="">{cell.length ? hm(seconds) : "–"}</span>
                          </button>
                          {cell.length > 1 && <span className="muted"> ({t("{count} entries", { count: cell.length })})</span>}
                        </td>
                      );
                    })}
                    <td className="end"><strong className="num" data-fmt="">{row.total}</strong></td>
                    <td>
                      <Row>
                        {row.editable && !row.running && (
                          <Button small onClick={() => void startOnRow(row)}>{t("Start")}</Button>
                        )}
                        {row.running && (
                          <Button small variant="danger" onClick={() => void stopTimer()}>{t("Stop")}</Button>
                        )}
                        <Button small variant="danger" onClick={() => setRemoveRow(row)}>{t("Remove row")}</Button>
                      </Row>
                    </td>
                  </tr>
                ))}
                {data.rows.length === 0 && (
                  <tr>
                    <td colSpan={10}>
                      <div className="empty">
                        <p>{t("No time tracked for this week.")}</p>
                        <Button onClick={() => setAdding(true)}>{t("+ Add row")}</Button>
                      </div>
                    </td>
                  </tr>
                )}
              </tbody>
              <tfoot>
                <tr>
                  <th scope="row" style={{ textAlign: "start" }}>{t("Total")}</th>
                  {data.day_totals.map((_total, i) => (
                    <td key={i}><span className="num" data-fmt="">{data.day_totals[i]}</span></td>
                  ))}
                  <td className="end"><strong className="num" data-fmt="">{data.week_total}</strong></td>
                  <td />
                </tr>
              </tfoot>
            </table>
          </div>
          <p className="muted">{t("Saved when you click Save in a cell.")}</p>
        </Stack>
      </Card>

      {panel && (
        <Card
          title={t("Entries in the cell")}
          actions={<Button small onClick={() => setPanel(null)}>{t("Close")}</Button>}
        >
          <Stack gap="small">
            <p>
              <strong><Data>{panel.row.project || panel.row.client || t("No project")}</Data></strong>
              {panel.row.task && <> · <Data>{panel.row.task}</Data></>}
              {" · "}
              {dayName(panelDay)}
            </p>
            {selectedEntries.length === 0 && !panel.newEntry && (
              <p className="muted">{t("No entries in this cell.")}</p>
            )}
            {selectedEntries.map((entry) => (
              <EntryEditor key={entry.id} entry={entry} onDone={async () => { await refresh(); }} />
            ))}
            {panel.row.editable && (
              <div>
                <strong>{t("+ Add another entry")}</strong>
                <NewEntryForm row={panel.row} day={panelDay} onDone={async () => { await refresh(); }} />
              </div>
            )}
            {!panel.row.editable && <p className="muted">{t("Client-only rows cannot be edited in the week grid.")}</p>}
          </Stack>
        </Card>
      )}

      <ConfirmDelete
        open={removeRow !== null}
        title={t("Remove row")}
        lost={t("All entries of this project and task in this week will be deleted.")}
        onClose={() => setRemoveRow(null)}
        onDelete={async () => {
          if (!removeRow?.project_id) return;
          try {
            await api.post(`${timesheetApi}/week/remove-row`, {
              project_id: removeRow.project_id,
              task_id: removeRow.task_id ?? 0,
              date: data.monday,
            });
            toast(t("Row removed."));
            setRemoveRow(null);
            setPanel(null);
            await refresh();
          } catch (e) {
            toast((e as Error).message, { tone: "bad" });
          }
        }}
      />
      <NewTaskDialog
        open={newTaskOpen}
        projectId={addProject ? Number(addProject) : null}
        onClose={() => setNewTaskOpen(false)}
        onCreated={(task) => {
          setAddTask(String(task.id));
          void client.invalidateQueries({ queryKey: ["timesheet", "tasks", addProject] });
        }}
      />
    </Stack>
  );
}

