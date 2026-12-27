import { useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  addDays,
  api,
  Badge,
  Button,
  CalendarNav,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  today,
  useLive,
  useSettings,
  useToast,
  formatDate,
  type Values,
} from "../../kit";
import type { BoardAssignment, BoardLane, PlanningBoard } from "./types/index.ts";

const BASE = "/api/v1/planning";

function daysBetween(from: string, to: string): number {
  return Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 86400000);
}

function laneKey(lane: BoardLane): string {
  return lane.is_open ? "open" : String(lane.user_id);
}

function AssignmentDialog({
  initial,
  defaultUserId,
  defaultDate,
  board,
  onClose,
}: {
  initial: BoardAssignment | null;
  defaultUserId: number | null;
  defaultDate: string;
  board: PlanningBoard;
  onClose: () => void;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [projectId, setProjectId] = useState(initial ? String(initial.project_id) : "");
  const [confirm, setConfirm] = useState(false);
  const tasks = useQuery({
    queryKey: ["planning", "project-tasks", projectId],
    queryFn: () => api.get<{ items: { id: number; name: string; status: string }[] }>("/api/v1/tasks", { project_id: projectId, per_page: 100 }),
    enabled: Boolean(projectId),
  });
  const taskOptions = [
    { value: "", label: t("No task") },
    ...(tasks.data?.items ?? []).map((task) => ({ value: String(task.id), label: task.name })),
  ];
  const fields = [
    {
      name: "user_id",
      label: t("Person"),
      type: "choice" as const,
      options: [
        { value: "", label: t("Open place") },
        ...board.people.map((person) => ({ value: String(person.id), label: person.name })),
      ],
    },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice" as const,
      required: true,
      options: board.projects.map((project) => ({ value: String(project.id), label: project.name })),
    },
    {
      name: "task_id",
      label: t("Task"),
      type: "choice" as const,
      options: taskOptions,
      help: projectId ? undefined : t("Choose a project to see its tasks."),
    },
    { name: "title", label: t("Title"), type: "text" as const, maxLength: 200 },
    { name: "start_date", label: t("Start Date"), type: "date" as const, required: true },
    { name: "end_date", label: t("End Date"), type: "date" as const, required: true },
    { name: "hours_per_day", label: t("Hours per day"), type: "hours" as const, required: true },
    { name: "notes", label: t("Notes"), type: "textarea" as const },
  ];
  const values: Values = initial
    ? {
        user_id: initial.user_id === null ? "" : String(initial.user_id),
        project_id: String(initial.project_id),
        task_id: initial.task_id === null ? "" : String(initial.task_id),
        title: initial.custom_title ?? "",
        start_date: initial.start_date,
        end_date: initial.end_date,
        hours_per_day: String(initial.hours_per_day),
        notes: initial.notes ?? "",
      }
    : {
        user_id: defaultUserId === null ? "" : String(defaultUserId),
        project_id: "",
        task_id: "",
        title: "",
        start_date: defaultDate,
        end_date: defaultDate,
        hours_per_day: "8",
        notes: "",
      };
  const optionalId = (value: unknown): number | null =>
    value === "" || value === null || value === undefined ? null : Number(value);
  const submit = async (input: Values) => {
    const body = {
      user_id: optionalId(input.user_id),
      project_id: Number(input.project_id),
      task_id: optionalId(input.task_id),
      title: input.title ? String(input.title) : null,
      start_date: String(input.start_date),
      end_date: String(input.end_date),
      hours_per_day: String(input.hours_per_day),
      notes: input.notes ? String(input.notes) : null,
    };
    if (initial) await api.put(`${BASE}/assignments/${initial.id}`, body);
    else await api.post(`${BASE}/assignments`, body);
    await client.invalidateQueries({ queryKey: ["planning", "schedule"] });
    toast(initial ? t("Work updated") : t("Work planned"));
    onClose();
  };
  const remove = async () => {
    if (!initial) return;
    await api.del(`${BASE}/assignments/${initial.id}`);
    await client.invalidateQueries({ queryKey: ["planning", "schedule"] });
    toast(t("Work removed"));
    onClose();
  };
  return (
    <>
      <Dialog open wide title={initial ? t("Edit assignment") : t("New assignment")} onClose={onClose}>
        <Form
          fields={fields}
          values={values}
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={onClose}
          onChange={(next) => {
            const chosen = String(next.project_id ?? "");
            if (chosen !== projectId) setProjectId(chosen);
          }}
          onSubmit={submit}
          noGuard
        >
          {initial && (
            <div className="row end">
              <Button variant="danger" onClick={() => setConfirm(true)}>
                {t("Delete")}
              </Button>
            </div>
          )}
        </Form>
      </Dialog>
      {initial && (
        <ConfirmDelete
          open={confirm}
          title={t("Delete assignment?")}
          lost={t("This removes the planned work from this schedule.")}
          onClose={() => setConfirm(false)}
          onDelete={remove}
        />
      )}
    </>
  );
}

type Editing = { assignment: BoardAssignment } | { assignment: null; userId: number | null; date: string } | null;

export default function SchedulePage() {
  const settings = useSettings();
  const client = useQueryClient();
  const toast = useToast();
  const [day, setDay] = useState(() => today(settings.timezone));
  const [view, setView] = useState<"week" | "day">("week");
  const [people, setPeople] = useState<string[]>([]);
  const togglePerson = (value: string) => setPeople((old) => (old.includes(value) ? old.filter((v) => v !== value) : [...old, value]));
  const [editing, setEditing] = useState<Editing>(null);
  const [dragging, setDragging] = useState<number | null>(null);
  const [hover, setHover] = useState<string | null>(null);
  const drag = useRef<{
    id: number;
    kind: "move" | "resize";
    start: BoardAssignment;
    grabbed: string;
    x: number;
    y: number;
    moved: boolean;
  } | null>(null);
  const suppressClick = useRef(false);

  const query = useQuery({
    queryKey: ["planning", "schedule", day, view, people.join(",")],
    queryFn: () => api.get<PlanningBoard>(`${BASE}/schedule`, { week_of: day, view, user_ids: people.length ? people.join(",") : undefined }),
  });
  useLive("planning.assignment.", () => void query.refetch());
  const board = query.data;

  const save = async (id: number, body: Record<string, unknown>, message: string) => {
    try {
      await api.put(`${BASE}/assignments/${id}`, body);
      toast(message);
      await client.invalidateQueries({ queryKey: ["planning", "schedule"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Could not save the change."), { tone: "bad" });
    }
  };

  const targetAt = (x: number, y: number): { lane: string; date: string } | null => {
    const cell = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-lane][data-date]");
    return cell ? { lane: cell.dataset.lane ?? "", date: cell.dataset.date ?? "" } : null;
  };

  const startDrag = (event: PointerEvent<HTMLElement>, assignment: BoardAssignment, grabbed: string, kind: "move" | "resize") => {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    event.stopPropagation();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { id: assignment.id, kind, start: assignment, grabbed, x: event.clientX, y: event.clientY, moved: false };
    setDragging(assignment.id);
  };
  const moveDrag = (event: PointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (!current) return;
    if (Math.abs(event.clientX - current.x) > 5 || Math.abs(event.clientY - current.y) > 5) current.moved = true;
    const at = targetAt(event.clientX, event.clientY);
    setHover(at ? `${at.lane}|${at.date}` : null);
  };
  const endDrag = (event: PointerEvent<HTMLElement>) => {
    const current = drag.current;
    drag.current = null;
    setDragging(null);
    setHover(null);
    if (!current) return;
    const at = targetAt(event.clientX, event.clientY);
    if (!at) return;
    if (current.kind === "resize") {
      const newEnd = at.date > current.start.start_date ? at.date : current.start.start_date;
      if (newEnd === current.start.end_date) return;
      suppressClick.current = true;
      void save(current.id, { end_date: newEnd }, t("End date changed"));
      return;
    }
    const offset = daysBetween(current.start.start_date, current.grabbed);
    const newStart = addDays(at.date, -offset);
    const length = daysBetween(current.start.start_date, current.start.end_date);
    const newEnd = addDays(newStart, length);
    const newUser = at.lane === "open" ? null : Number(at.lane);
    if (newStart === current.start.start_date && newUser === current.start.user_id) return;
    suppressClick.current = true;
    void save(current.id, { user_id: newUser, start_date: newStart, end_date: newEnd }, t("Work moved"));
  };
  const cancelDrag = () => {
    drag.current = null;
    setDragging(null);
    setHover(null);
  };

  const openEdit = (assignment: BoardAssignment) => {
    if (suppressClick.current) {
      suppressClick.current = false;
      return;
    }
    setEditing({ assignment });
  };
  const resizeKeys = (event: KeyboardEvent<HTMLElement>, assignment: BoardAssignment) => {
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
    event.preventDefault();
    const next = addDays(assignment.end_date, event.key === "ArrowRight" ? 1 : -1);
    const end = next < assignment.start_date ? assignment.start_date : next;
    if (end === assignment.end_date) return;
    void save(assignment.id, { end_date: end }, t("End date changed"));
  };

  if (!board) {
    return (
      <Stack gap="large">
        <PageHead title={t("Team Schedule")} sub={t("Plan people on projects in real hours")} />
        {query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />}
      </Stack>
    );
  }

  const title =
    board.view === "day"
      ? formatDate(board.days[0] ?? day, settings, true)
      : `${formatDate(board.start_date, settings)} – ${formatDate(board.end_date, settings)}`;
  const todayText = today(settings.timezone);
  const step = board.view === "day" ? 1 : 7;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Team Schedule")}
        sub={t("Plan people on projects in real hours")}
        actions={
          board.can_edit ? (
            <Button
              variant="primary"
              onClick={() => setEditing({ assignment: null, userId: null, date: board.start_date })}
            >
              {t("New assignment")}
            </Button>
          ) : undefined
        }
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      <Card>
        <Stack>
          <Row between>
            <CalendarNav
              title={title}
              onPrevious={() => setDay(addDays(day, -step))}
              onToday={() => setDay(todayText)}
              onNext={() => setDay(addDays(day, step))}
            />
            <Row>
              <Button small variant={view === "week" ? "primary" : "plain"} aria-pressed={view === "week"} onClick={() => setView("week")}>
                {t("Week")}
              </Button>
              <Button small variant={view === "day" ? "primary" : "plain"} aria-pressed={view === "day"} onClick={() => setView("day")}>
                {t("Day")}
              </Button>
            </Row>
          </Row>
          <Row between>
            {board.can_edit && board.people.length > 0 ? (
              <div className="field">
                <span id="planning-people-label">{t("People")}</span>
                <div className="checks" role="group" aria-labelledby="planning-people-label">
                  {board.people.map((choice) => (
                    <label key={choice.id} className="check">
                      <input
                        type="checkbox"
                        checked={people.includes(String(choice.id))}
                        onChange={() => togglePerson(String(choice.id))}
                      />
                      <span data-raw="">{choice.name}</span>
                    </label>
                  ))}
                </div>
              </div>
            ) : (
              <span />
            )}
            <Row>
              <Badge tone="neutral">{t("Free")}</Badge>
              <Badge tone="info">{t("Some work")}</Badge>
              <Badge tone="warn">{t("Full")}</Badge>
              <Badge tone="bad">{t("Over capacity")}</Badge>
            </Row>
          </Row>
          {board.holidays.length > 0 && (
            <Row>
              {board.holidays.map((holiday) => (
                <span key={holiday.id} className="row">
                  <Badge tone="warn">{t("Holiday")}</Badge>
                  <Data>{holiday.name}</Data>
                  <DateText value={holiday.start_date} /> – <DateText value={holiday.end_date} />
                </span>
              ))}
            </Row>
          )}
          {board.lanes.length === 0 ? (
            <EmptyState title={t("No people to show.")} text={t("Add people first, then plan their work.")} />
          ) : (
            <div className="table-wrap" tabIndex={0} role="group" aria-label={t("Team Schedule")}>
              <table>
                <caption className="sr-only">{t("Team Schedule")}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t("Person")}</th>
                    {board.days.map((date) => (
                      <th key={date} scope="col">
                        <DateText value={date} weekday />
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {board.milestones.length > 0 && (
                    <tr>
                      <th scope="row">{t("Milestones")}</th>
                      {board.days.map((date) => (
                        <td key={date} style={{ verticalAlign: "top" }}>
                          {board.milestones
                            .filter((milestone) => milestone.due_date === date)
                            .map((milestone) => (
                              <div key={milestone.id} style={{ marginBlockEnd: "0.25rem" }}>
                                <Badge tone="info">
                                  <Data>{milestone.name}</Data>
                                </Badge>
                                <div className="muted">
                                  <Data>{milestone.project_name}</Data>
                                </div>
                              </div>
                            ))}
                        </td>
                      ))}
                    </tr>
                  )}
                  {board.lanes.map((lane) => {
                    const key = laneKey(lane);
                    return (
                      <tr key={key}>
                        <th scope="row">
                          <div>{lane.is_open ? t("Open places") : <Data>{lane.display_name}</Data>}</div>
                          <div className="muted">
                            {lane.is_open ? (
                              <Hours hours={lane.planned_hours} />
                            ) : (
                              <>
                                <Hours hours={lane.planned_hours} /> / <Hours hours={lane.capacity_hours} />
                              </>
                            )}
                          </div>
                        </th>
                        {lane.cells.map((cell) => {
                          const cellKey = `${key}|${cell.date}`;
                          const style: CSSProperties = {
                            verticalAlign: "top",
                            minInlineSize: board.view === "week" ? "6.5rem" : "12rem",
                            outline: hover === cellKey ? "2px dashed var(--accent)" : undefined,
                            ...(lane.is_open
                              ? {}
                              : cell.over_capacity
                                ? { background: "color-mix(in oklab, var(--bad) 16%, var(--surface))" }
                                : cell.busy_percent > 0
                                  ? {
                                      background: `color-mix(in oklab, var(--heat) ${Math.min(28, Math.round(cell.busy_percent * 0.28))}%, var(--surface))`,
                                    }
                                  : {}),
                          };
                          const tone = cell.over_capacity ? "bad" : cell.busy_percent >= 100 ? "warn" : "neutral";
                          return (
                            <td key={cell.date} data-lane={key} data-date={cell.date} style={style}>
                              <div className="stack small">
                                {cell.is_holiday && (
                                  <div>
                                    <Badge tone="warn">{t("Holiday")}</Badge>
                                    {cell.holiday_name && <Data>{cell.holiday_name}</Data>}
                                  </div>
                                )}
                                {cell.leave.map((leave) => (
                                  <div key={leave.leave_type}>
                                    <Badge tone="info">{t("Leave")}</Badge> <Data>{leave.leave_type}</Data>{" "}
                                    <Hours hours={leave.hours} />
                                  </div>
                                ))}
                                {lane.is_open ? (
                                  cell.planned_hours > 0 && (
                                    <div>
                                      <Hours hours={cell.planned_hours} />
                                    </div>
                                  )
                                ) : (
                                  <div className="row">
                                    <span>
                                      <Hours hours={cell.planned_hours} /> / <Hours hours={cell.capacity_hours} />
                                    </span>
                                    {cell.busy_percent > 0 && (
                                      <Badge tone={tone}>
                                        <span data-fmt="">{cell.busy_percent}%</span>
                                      </Badge>
                                    )}
                                  </div>
                                )}
                                {cell.logged_hours > 0 && (
                                  <div>
                                    {t("Logged hours")} <Hours hours={cell.logged_hours} />
                                  </div>
                                )}
                                {cell.assignments.map((assignment) => (
                                  <div
                                    key={assignment.id}
                                    className="row"
                                    style={{ flexWrap: "nowrap", gap: "0.2rem", opacity: dragging === assignment.id ? 0.5 : 1 }}
                                  >
                                    <Button
                                      small
                                      onClick={() => openEdit(assignment)}
                                      aria-label={t("Edit work: {title}", { title: assignment.title })}
                                      onPointerDown={
                                        board.can_edit ? (event) => startDrag(event, assignment, cell.date, "move") : undefined
                                      }
                                      onPointerMove={board.can_edit ? moveDrag : undefined}
                                      onPointerUp={board.can_edit ? endDrag : undefined}
                                      onPointerCancel={board.can_edit ? cancelDrag : undefined}
                                      style={{
                                        flex: 1,
                                        minInlineSize: 0,
                                        justifyContent: "flex-start",
                                        cursor: board.can_edit ? "grab" : undefined,
                                        touchAction: board.can_edit ? "none" : undefined,
                                      }}
                                    >
                                      <span
                                        aria-hidden="true"
                                        style={{
                                          inlineSize: "0.6rem",
                                          blockSize: "0.6rem",
                                          borderRadius: 3,
                                          flex: "none",
                                          background: assignment.project_color ?? "var(--c1)",
                                        }}
                                      />
                                      <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                        <Data>{assignment.title}</Data>
                                      </span>
                                    </Button>
                                    {board.can_edit && cell.date === assignment.end_date && (
                                      <Button
                                        small
                                        aria-label={t("Make longer: {title}", { title: assignment.title })}
                                        onPointerDown={(event) => startDrag(event, assignment, cell.date, "resize")}
                                        onPointerMove={moveDrag}
                                        onPointerUp={endDrag}
                                        onPointerCancel={cancelDrag}
                                        onKeyDown={(event) => resizeKeys(event, assignment)}
                                        style={{ cursor: "ew-resize", touchAction: "none", paddingInline: "0.4rem" }}
                                      >
                                        <span aria-hidden="true">›</span>
                                      </Button>
                                    )}
                                  </div>
                                ))}
                                {cell.tasks.map((task) => (
                                  <div key={task.id} className="row" style={{ flexWrap: "nowrap", gap: "0.2rem" }}>
                                    <span
                                      aria-hidden="true"
                                      style={{
                                        inlineSize: "0.6rem",
                                        blockSize: "0.6rem",
                                        borderRadius: 3,
                                        flex: "none",
                                        background: task.project_color ?? "var(--c2)",
                                      }}
                                    />
                                    <LinkButton to={`/tasks/${task.id}`} small>
                                      <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                        <Data>{task.name}</Data>
                                      </span>
                                    </LinkButton>
                                    {task.estimated_hours !== null && (
                                      <span>
                                        <Hours hours={task.estimated_hours} />
                                      </span>
                                    )}
                                  </div>
                                ))}
                                {board.can_edit && (
                                  <Button
                                    small
                                    variant="quiet"
                                    aria-label={t("Plan work on {date}", { date: formatDate(cell.date, settings) })}
                                    onClick={() => setEditing({ assignment: null, userId: lane.user_id, date: cell.date })}
                                  >
                                    +
                                  </Button>
                                )}
                              </div>
                            </td>
                          );
                        })}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </Stack>
      </Card>
      {editing && (
        <AssignmentDialog
          initial={editing.assignment}
          defaultUserId={"userId" in editing ? editing.userId : null}
          defaultDate={"date" in editing ? editing.date : board.start_date}
          board={board}
          onClose={() => setEditing(null)}
        />
      )}
    </Stack>
  );
}
