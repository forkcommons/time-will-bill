// The calendar: day, week, month and agenda views of events, tasks and time entries, with
// holidays and time off, filters, colours, export, recurring blocks and the detail dialogs.
import { useEffect, useMemo, useRef, useState, type DragEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearchParams } from "react-router";
import {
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
  Facts,
  Form,
  Hours,
  isTyping,
  LinkButton,
  Loading,
  Menu,
  MonthGrid,
  PageHead,
  Progress,
  Row,
  Stack,
  TimeGrid,
  addDays,
  addMonths,
  monthTitle,
  startOfWeek,
  t,
  today,
  useLive,
  useSettings,
  useToast,
  type Field,
  type Option,
  type Values,
} from "../../kit";
import "./calendar.css";
import {
  EventTypeBadge,
  calendarApi,
  dataApi,
  entriesApi,
  groupDate,
  iso,
  localParts,
  longDate,
  reminderText,
  sessionEvents,
  shortDate,
  sourceLabel,
  timeText,
  zonedMs,
} from "./parts.tsx";
import type { RecurringBlock } from "../timerules/types/index.ts";
import type { CalendarEntry, DataReply, Event, OptionsReply } from "./types/index.ts";

type Selected =
  | { kind: "event"; id: number }
  | { kind: "entry"; id: number }
  | { kind: "task"; id: number }
  | { kind: "overlay"; id: string };

interface BlockMeta {
  kind: "event" | "entry";
  id: number;
  startMs: number;
  endMs: number;
  startDate: string;
  startMinute: number;
  endMinute: number;
}

function hhmm(minutes: number): string {
  const m = Math.max(0, Math.min(1439, Math.round(minutes)));
  return `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}

function addMinutesToLocal(date: string, minute: number, tz?: string): { date: string; time: string; ms: number } {
  const ms = zonedMs(date, hhmm(minute), tz);
  const parts = localParts(iso(ms), tz);
  return { date: parts.date, time: parts.time, ms };
}

function storedValue(key: string): string {
  try {
    return localStorage.getItem(key) ?? "";
  } catch {
    return "";
  }
}

function saveValue(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // No storage: the choice holds for this visit only.
  }
}

function rangeOf(view: string, baseView: string, date: string, weekStart: number) {
  const kind = view === "agenda" ? baseView : view;
  if (kind === "day") return { kind, start: date, end: addDays(date, 1), endDate: date };
  if (kind === "week") {
    const start = startOfWeek(date, weekStart);
    return { kind, start, end: addDays(start, 7), endDate: addDays(start, 6) };
  }
  const first = `${date.slice(0, 7)}-01`;
  const next = addMonths(first, 1);
  return { kind, start: first, end: next, endDate: addDays(next, -1) };
}

function Chip({
  label,
  color,
  onClick,
  draggable,
  onDragStart,
}: {
  label: string;
  color: string;
  onClick: () => void;
  draggable?: boolean;
  onDragStart?: (e: DragEvent<HTMLButtonElement>) => void;
}) {
  return (
    <button
      type="button"
      className="cal-chip"
      draggable={draggable}
      onDragStart={onDragStart}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
    >
      <span className="cal-dot" style={{ background: color }} aria-hidden="true" />
      <span className="cal-label">
        <Data>{label}</Data>
      </span>
    </button>
  );
}

function RecurringDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const [block, setBlock] = useState<RecurringBlock | null>(null);
  const query = useQuery({
    queryKey: ["calendar", "recurring"],
    queryFn: () => api.get<{ blocks: RecurringBlock[] }>("/api/v1/recurring-blocks"),
    enabled: open,
  });
  const remove = async () => {
    if (!block) return;
    await api.del(`/api/v1/recurring-blocks/${block.id}`);
    await client.invalidateQueries({ queryKey: ["calendar", "recurring"] });
    toast(t("Recurring block deleted"));
    setBlock(null);
  };
  return (
    <>
      <Dialog
        open={open}
        title={t("Recurring Time Blocks")}
        onClose={onClose}
        actions={
          <>
            <LinkButton small to="/recurring-blocks/new" variant="primary">
              {t("New Recurring Block")}
            </LinkButton>
            <Button onClick={onClose}>{t("Close")}</Button>
          </>
        }
      >
        <Stack>
          <p className="muted">{t("Manage your recurring time entry templates.")}</p>
          <ErrorBox error={query.error} retry={() => void query.refetch()} />
          {query.isPending && <Loading />}
          {query.data && !query.data.blocks.length && <p className="muted">{t("No recurring blocks yet")}</p>}
          {query.data?.blocks.map((item) => (
            <Card key={item.id}>
              <Row between>
                <strong>
                  <Data>{item.name}</Data>
                </strong>
                <Badge tone={item.is_active ? "good" : "neutral"}>{item.is_active ? t("Active") : t("Inactive")}</Badge>
              </Row>
              <p className="muted">
                <Data>{item.project_name ?? t("Unknown Project")}</Data>
                {" · "}
                <Data>{item.recurrence}</Data>
                {item.weekdays ? (
                  <>
                    {" ("}
                    <Data>{item.weekdays}</Data>
                    {")"}
                  </>
                ) : null}
                {" · "}
                <span data-fmt="">
                  {item.start_time_local} – {item.end_time_local}
                </span>
              </p>
              <Row>
                <LinkButton small to={`/recurring-blocks/${item.id}/edit`}>
                  {t("Edit")}
                </LinkButton>
                <Button small variant="danger" onClick={() => setBlock(item)}>
                  {t("Delete")}
                </Button>
              </Row>
            </Card>
          ))}
        </Stack>
      </Dialog>
      <ConfirmDelete
        open={block !== null}
        title={t("Delete Recurring Block")}
        lost={t("Are you sure you want to delete this recurring block?")}
        label={t("Delete")}
        onClose={() => setBlock(null)}
        onDelete={remove}
      />
    </>
  );
}

interface CreateInitial {
  key: number;
  projectId: string;
  date: string;
  time: string;
  snap: number;
}

function CreateEntryDialog({
  initial,
  options,
  onClose,
  onDone,
}: {
  initial: CreateInitial;
  options: OptionsReply;
  onClose: () => void;
  onDone: () => Promise<unknown>;
}) {
  const toast = useToast();
  const settings = useSettings();
  const startMs = zonedMs(initial.date, initial.time, settings.timezone);
  const start = localParts(iso(startMs), settings.timezone);
  const finish = localParts(iso(startMs + initial.snap * 60000), settings.timezone);
  const project = options.projects.find((p) => String(p.id) === initial.projectId);
  const locked = project ? !project.client_billable : false;
  const defaultBillable = project ? project.billable && project.client_billable : true;
  const fields: Field[] = [
    {
      name: "projectId",
      label: t("Project"),
      type: "choice",
      required: true,
      placeholder: t("Select a project..."),
      options: options.projects.map((p): Option => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "taskId",
      label: t("Task"),
      type: "choice",
      placeholder: t("No task"),
      options: options.tasks
        .filter((task) => task.project_id === project?.id)
        .map((task): Option => ({ value: String(task.id), label: task.name })),
    },
    { name: "startDate", label: t("Start Date"), type: "date", required: true },
    { name: "startTime", label: t("Start Time"), type: "time", required: true },
    { name: "endDate", label: t("End Date"), type: "date", required: true },
    { name: "endTime", label: t("End Time"), type: "time", required: true },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "tags", label: t("Tags"), type: "tags" },
    {
      name: "billable",
      label: t("Billable"),
      type: "switch",
      help: locked
        ? t("This client is non-billable; time entries cannot be marked billable.")
        : undefined,
    },
  ];
  const values: Values = {
    projectId: initial.projectId,
    taskId: "",
    startDate: start.date,
    startTime: start.time,
    endDate: finish.date,
    endTime: finish.time,
    notes: "",
    tags: [],
    billable: defaultBillable,
  };
  return (
    <Dialog open title={t("Create Time Entry")} onClose={onClose} wide>
      <p className="muted">{t("Drag across a time range in day or week view to create a tracked entry. Snaps to your rounding interval ({minutes} min).", { minutes: options.snapMinutes })}</p>
      <Form
        fields={fields}
        values={values}
        submitLabel={t("Create")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (out) => {
          const s = zonedMs(String(out.startDate), String(out.startTime || "00:00"), settings.timezone);
          const e = zonedMs(String(out.endDate), String(out.endTime || "00:00"), settings.timezone);
          if (e <= s) throw new Error(t("The end is before the start."));
          const tags = Array.isArray(out.tags) ? (out.tags as string[]).join(", ") : String(out.tags ?? "");
          await api.post(entriesApi, {
            project_id: Number(out.projectId),
            task_id: out.taskId !== "" && out.taskId !== null && out.taskId !== undefined ? Number(out.taskId) : null,
            start_time: iso(s),
            end_time: iso(e),
            notes: String(out.notes ?? "").trim() || null,
            tags: tags.trim() || null,
            billable: locked ? false : Boolean(out.billable),
          });
          await onDone();
          toast(t("Entry created successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

function DuplicateDialog({ entry, onClose, onDone }: { entry: CalendarEntry; onClose: () => void; onDone: () => Promise<unknown> }) {
  const toast = useToast();
  const settings = useSettings();
  const start = localParts(entry.start, settings.timezone);
  const durationMs = Math.max(60000, Date.parse(entry.end) - Date.parse(entry.start));
  const nextDay = addDays(start.date, 1);
  const fields: Field[] = [
    { name: "date", label: t("New start date"), type: "date", required: true },
    { name: "time", label: t("New start time"), type: "time", required: true },
  ];
  return (
    <Dialog open title={t("Duplicate Entry")} onClose={onClose}>
      <p className="muted">{t("Enter new start time (YYYY-MM-DD HH:MM):")}</p>
      <Form
        fields={fields}
        values={{ date: nextDay, time: start.time }}
        submitLabel={t("Duplicate")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (out) => {
          const newStart = zonedMs(String(out.date), String(out.time || "00:00"), settings.timezone);
          await api.post(entriesApi, {
            project_id: entry.projectId,
            task_id: entry.taskId,
            start_time: iso(newStart),
            end_time: iso(newStart + durationMs),
            notes: entry.notes,
            tags: entry.tags,
            billable: entry.billable,
          });
          await onDone();
          toast(t("Entry duplicated successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function CalendarView() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const tz = settings.timezone;
  const weekStart = settings.week_start_day ?? 1;
  const [params, setParams] = useSearchParams();

  const optionsQuery = useQuery({
    queryKey: ["calendar", "options"],
    queryFn: () => api.get<OptionsReply>(`${calendarApi}/options`),
  });
  const options = optionsQuery.data;

  const view = params.get("view") || options?.defaultView || storedValue("twb.calendar.view") || "month";
  const date = params.get("date") || today(tz);
  const [baseView, setBaseView] = useState(() => storedValue("twb.calendar.baseView") || "month");
  const range = rangeOf(view, baseView, date, weekStart);
  const startMs = zonedMs(range.start, "00:00", tz);
  const endExclusiveMs = zonedMs(range.end, "00:00", tz);
  const endInclusiveMs = endExclusiveMs - 1000;

  const dataQuery = useQuery({
    queryKey: ["calendar", "data", iso(startMs), iso(endInclusiveMs)],
    queryFn: () => api.get<DataReply>(dataApi, { start: iso(startMs), end: iso(endInclusiveMs) }),
  });
  const data = dataQuery.data;

  useLive("calendar.event.", () => void dataQuery.refetch());
  useLive("time_entry.", () => void dataQuery.refetch());

  const setDate = (next: string) => {
    const nextParams = new URLSearchParams(params);
    nextParams.set("view", view);
    nextParams.set("date", next);
    setParams(nextParams, { replace: true });
  };
  const changeView = (next: string) => {
    saveValue("twb.calendar.view", next);
    if (next !== "agenda") {
      setBaseView(next);
      saveValue("twb.calendar.baseView", next);
    }
    const nextParams = new URLSearchParams(params);
    nextParams.set("view", next);
    nextParams.set("date", date);
    setParams(nextParams, { replace: true });
  };
  const move = (step: number) => {
    const kind = range.kind;
    if (kind === "day") setDate(addDays(date, step));
    else if (kind === "week") setDate(addDays(date, 7 * step));
    else setDate(addMonths(`${date.slice(0, 7)}-01`, step));
  };
  const goToday = () => setDate(today(tz));

  // The colours of the person.
  const [colorEvents, setColorEvents] = useState("#2563eb");
  const [colorTasks, setColorTasks] = useState("#b45309");
  const [colorEntries, setColorEntries] = useState("#047857");
  const colorSeeded = useRef(false);
  useEffect(() => {
    if (!options || colorSeeded.current) return;
    colorSeeded.current = true;
    setColorEvents(options.typeColors.event);
    setColorTasks(options.typeColors.task);
    setColorEntries(options.typeColors.time_entry);
  }, [options]);
  const colors = {
    event: options?.typeColors.event ?? "#2563eb",
    task: options?.typeColors.task ?? "#b45309",
    time_entry: options?.typeColors.time_entry ?? "#047857",
    time_entry_running: options?.typeColors.time_entry_running ?? "#0e7490",
    holiday: options?.typeColors.holiday ?? "#9333ea",
    time_off: options?.typeColors.time_off ?? "#ec4899",
  };

  // Filters.
  const [showEvents, setShowEvents] = useState(true);
  const [showTasks, setShowTasks] = useState(true);
  const [showEntries, setShowEntries] = useState(true);
  const [showHolidays, setShowHolidays] = useState(true);
  const [showTimeOff, setShowTimeOff] = useState(true);
  const [projectFilter, setProjectFilter] = useState("");
  const [taskFilter, setTaskFilter] = useState("");
  const [tagsFilter, setTagsFilter] = useState("");
  const [billableOnly, setBillableOnly] = useState(false);
  const [assignProject, setAssignProject] = useState("");
  const projectFilterRef = useRef<HTMLSelectElement>(null);

  const clearFilters = () => {
    setProjectFilter("");
    setTaskFilter("");
    setTagsFilter("");
    setBillableOnly(false);
  };

  const visibleEvents = useMemo(() => (data && showEvents ? data.events : []), [data, showEvents]);
  const visibleTasks = useMemo(() => (data && showTasks ? data.tasks : []), [data, showTasks]);
  const visibleEntries = useMemo(() => {
    if (!data || !showEntries) return [];
    const needle = tagsFilter.trim().toLowerCase();
    return data.time_entries.filter((entry) => {
      if (projectFilter && String(entry.projectId) !== projectFilter) return false;
      if (taskFilter && String(entry.taskId) !== taskFilter) return false;
      if (needle && !(entry.notes ?? "").toLowerCase().includes(needle)) return false;
      if (billableOnly && !entry.billable) return false;
      return true;
    });
  }, [data, showEntries, projectFilter, taskFilter, tagsFilter, billableOnly]);
  const visibleHolidays = useMemo(() => (data && showHolidays ? data.holidays : []), [data, showHolidays]);
  const visibleTimeOff = useMemo(() => (data && showTimeOff ? data.time_off : []), [data, showTimeOff]);
  const overlays = useMemo(() => [...visibleHolidays, ...visibleTimeOff], [visibleHolidays, visibleTimeOff]);

  const totalHours = visibleEntries.reduce((sum, entry) => sum + entry.durationHours, 0);

  // Dialogs and small actions.
  const [selected, setSelected] = useState<Selected | null>(null);
  const [askingDelete, setAskingDelete] = useState(false);
  const [createEntry, setCreateEntry] = useState<CreateInitial | null>(null);
  const [duplicateEntry, setDuplicateEntry] = useState<CalendarEntry | null>(null);
  const [recurringOpen, setRecurringOpen] = useState(false);
  const suppressClick = useRef(0);
  const gridWrapRef = useRef<HTMLDivElement>(null);
  const monthWrapRef = useRef<HTMLDivElement>(null);
  const metaRef = useRef(new Map<string, BlockMeta>());

  const refresh = () => client.invalidateQueries({ queryKey: ["calendar"] });

  const saveColors = async () => {
    try {
      await api.put("/api/v1/settings/calendar", {
        calendar_color_events: colorEvents,
        calendar_color_tasks: colorTasks,
        calendar_color_time_entries: colorEntries,
      });
      colorSeeded.current = false;
      await Promise.all([
        client.invalidateQueries({ queryKey: ["calendar", "options"] }),
        client.invalidateQueries({ queryKey: ["calendar", "data"] }),
      ]);
      toast(t("Saved"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const exportUrl = (format: "ical" | "csv") =>
    `/api/calendar/export?start=${encodeURIComponent(iso(startMs))}&end=${encodeURIComponent(iso(endExclusiveMs))}&format=${format}${projectFilter ? `&project_id=${projectFilter}` : ""}`;

  const eventColor = (event: Event) => event.color || colors.event;
  const entryColor = (entry: CalendarEntry) => (entry.isRunning ? colors.time_entry_running : colors.time_entry);

  const openCreateEntry = (day: string, time: string) => {
    if (!assignProject) {
      toast(t("Please select a project for new entries"));
      return;
    }
    setCreateEntry({ key: Date.now(), projectId: assignProject, date: day, time, snap: data?.snapMinutes ?? 15 });
  };

  const moveItem = async (kind: "event" | "entry", id: number, newStartMs: number, newEndMs: number, resized = false) => {
    try {
      if (kind === "event") {
        if (resized) await api.post(`${sessionEvents}/${id}/resize`, { end: iso(newEndMs) });
        else await api.post(`${sessionEvents}/${id}/move`, { start: iso(newStartMs), end: iso(newEndMs) });
        toast(resized ? t("Event resized successfully") : t("Event moved successfully"));
      } else {
        await api.patch(`${entriesApi}/${id}`, { start_time: iso(newStartMs), end_time: iso(newEndMs) });
        toast(t("Entry updated"));
      }
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const deleteSelected = async () => {
    if (!selected) return;
    try {
      if (selected.kind === "event") await api.del(`${calendarApi}/events/${selected.id}`);
      else if (selected.kind === "entry") await api.del(`${entriesApi}/${selected.id}`);
      else return;
      await refresh();
      toast(t("Deleted"));
      setSelected(null);
      setAskingDelete(false);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  // ---- month view
  const firstOfMonth = `${date.slice(0, 7)}-01`;
  const monthGridStart = startOfWeek(firstOfMonth, weekStart);

  const monthChip = (label: string, color: string, kind: "event" | "entry" | "task" | "overlay", id: number | string, day: string, startMsValue?: number, endMsValue?: number) => {
    const draggable = kind === "event" || kind === "entry";
    return (
      <Chip
        key={`${kind}-${id}`}
        label={label}
        color={color}
        draggable={draggable}
        onDragStart={(e) => {
          if (!draggable || startMsValue === undefined || endMsValue === undefined) return;
          e.dataTransfer.setData("text/plain", JSON.stringify({ kind, id, day, startMs: startMsValue, endMs: endMsValue }));
        }}
        onClick={() => setSelected(kind === "overlay" ? { kind: "overlay", id: String(id) } : { kind, id: Number(id) })}
      />
    );
  };

  const monthDay = (day: string): ReactNode => {
    const chips: ReactNode[] = [];
    for (const overlay of overlays) {
      if (overlay.start.slice(0, 10) === day) {
        chips.push(monthChip(overlay.title, overlay.color, "overlay", overlay.id, day));
      }
    }
    for (const task of visibleTasks) {
      if (task.dueDate === day) chips.push(monthChip(task.title, task.color, "task", task.id, day));
    }
    for (const event of visibleEvents) {
      if (localParts(event.start, tz).date === day) {
        chips.push(monthChip(event.title, eventColor(event), "event", event.id, day, Date.parse(event.start), Date.parse(event.end)));
      }
    }
    for (const entry of visibleEntries) {
      if (localParts(entry.start, tz).date === day) {
        chips.push(monthChip(entry.title, entryColor(entry), "entry", entry.id, day, Date.parse(entry.start), Date.parse(entry.end)));
      }
    }
    if (!chips.length) return null;
    return (
      <>
        {chips.slice(0, 3)}
        {chips.length > 3 && <span className="cal-chip more">{t("{count} more", { count: chips.length - 3 })}</span>}
      </>
    );
  };

  const onMonthDrop = async (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    const raw = e.dataTransfer.getData("text/plain");
    if (!raw) return;
    let drag: { kind: "event" | "entry"; id: number; day: string; startMs: number; endMs: number };
    try {
      drag = JSON.parse(raw) as typeof drag;
    } catch {
      return;
    }
    const cell = (e.target as HTMLElement).closest("td");
    if (!cell || !monthWrapRef.current) return;
    const cells = [...monthWrapRef.current.querySelectorAll("tbody td")];
    const index = cells.indexOf(cell);
    if (index < 0) return;
    const targetDay = addDays(monthGridStart, index);
    if (targetDay === drag.day) return;
    const original = localParts(iso(drag.startMs), tz);
    const targetMs = zonedMs(targetDay, original.time, tz);
    const durationMs = Math.max(60000, drag.endMs - drag.startMs);
    await moveItem(drag.kind, drag.id, targetMs, targetMs + durationMs);
  };

  // ---- week and day view
  const gridDays = range.kind === "day" ? [range.start] : Array.from({ length: 7 }, (_, i) => addDays(range.start, i));
  const blocks: { id: string; date: string; start: number; end: number; label: ReactNode; onClick: () => void }[] = [];
  const blockMeta = new Map<string, BlockMeta>();
  for (const event of visibleEvents) {
    if (event.allDay) continue;
    const start = localParts(event.start, tz);
    if (!gridDays.includes(start.date)) continue;
    const durationMinutes = Math.max(1, Math.round((Date.parse(event.end) - Date.parse(event.start)) / 60000));
    const endMinute = Math.min(1440, start.minutes + durationMinutes);
    if (start.minutes >= 1440) continue;
    const key = `event-${event.id}`;
    blockMeta.set(key, {
      kind: "event",
      id: event.id,
      startMs: Date.parse(event.start),
      endMs: Date.parse(event.end),
      startDate: start.date,
      startMinute: start.minutes,
      endMinute,
    });
    blocks.push({
      id: key,
      date: start.date,
      start: start.minutes,
      end: Math.max(endMinute, start.minutes + 15),
      label: (
        <span className="cal-block" data-cal-kind="event" data-cal-id={event.id}>
          <span className="cal-dot" style={{ background: eventColor(event) }} aria-hidden="true" />
          <Data>{event.title}</Data>
          <span data-fmt=""> {timeText(event.start, settings)}</span>
        </span>
      ),
      onClick: () => {
        if (Date.now() - suppressClick.current < 300) return;
        setSelected({ kind: "event", id: event.id });
      },
    });
  }
  for (const entry of visibleEntries) {
    const start = localParts(entry.start, tz);
    if (!gridDays.includes(start.date)) continue;
    const durationMinutes = Math.max(1, Math.round(entry.durationSeconds / 60));
    const endMinute = Math.min(1440, start.minutes + durationMinutes);
    if (start.minutes >= 1440) continue;
    const key = `entry-${entry.id}`;
    blockMeta.set(key, {
      kind: "entry",
      id: entry.id,
      startMs: Date.parse(entry.start),
      endMs: Date.parse(entry.end),
      startDate: start.date,
      startMinute: start.minutes,
      endMinute,
    });
    blocks.push({
      id: key,
      date: start.date,
      start: start.minutes,
      end: Math.max(endMinute, start.minutes + 15),
      label: (
        <span className="cal-block" data-cal-kind="entry" data-cal-id={entry.id}>
          <span className="cal-dot" style={{ background: entryColor(entry) }} aria-hidden="true" />
          <Data>{entry.title}</Data>
          <span data-fmt=""> {timeText(entry.start, settings)}</span>
        </span>
      ),
      onClick: () => {
        if (Date.now() - suppressClick.current < 300) return;
        setSelected({ kind: "entry", id: entry.id });
      },
    });
  }
  metaRef.current = blockMeta;

  const onGridPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    const blockEl = target.closest<HTMLElement>(".block");
    if (!blockEl) return;
    const tag = blockEl.querySelector<HTMLElement>("[data-cal-kind]");
    const kind = tag?.dataset.calKind as "event" | "entry" | undefined;
    const id = Number(tag?.dataset.calId);
    if (!kind || !Number.isFinite(id)) return;
    const key = `${kind}-${id}`;
    const meta = metaRef.current.get(key);
    if (!meta) return;
    const column = blockEl.closest<HTMLElement>(".timegrid-day");
    const wrap = gridWrapRef.current;
    if (!column || !wrap) return;
    const colRect = column.getBoundingClientRect();
    const blockRect = blockEl.getBoundingClientRect();
    const snap = Math.max(1, data?.snapMinutes ?? 15);
    const minuteAt = (clientY: number, rect: DOMRect) => (rect.height ? ((clientY - rect.top) / rect.height) * 1440 : 0);
    const mode: "move" | "resize" = e.clientY > blockRect.bottom - 10 ? "resize" : "move";
    const grabOffset = minuteAt(e.clientY, colRect) - meta.startMinute;
    const durationMs = Math.max(60000, meta.endMs - meta.startMs);
    e.preventDefault();
    e.stopPropagation();
    let moved = false;
    const columns = [...wrap.querySelectorAll<HTMLElement>(".timegrid-day")];
    const onMove = () => {
      moved = true;
    };
    const onUp = (up: PointerEvent) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      if (!moved) return;
      suppressClick.current = Date.now();
      const columnIndex = columns.findIndex((col) => {
        const rect = col.getBoundingClientRect();
        return up.clientX >= rect.left && up.clientX <= rect.right;
      });
      const targetDate = columnIndex >= 0 ? (gridDays[columnIndex] ?? meta.startDate) : meta.startDate;
      const targetColumn = columns[columnIndex >= 0 ? columnIndex : columns.indexOf(column)] ?? column;
      const pointerMinute = Math.max(0, Math.min(1440, minuteAt(up.clientY, targetColumn.getBoundingClientRect())));
      if (mode === "move") {
        const snapped = Math.round((pointerMinute - grabOffset) / snap) * snap;
        const startMinute = Math.max(0, Math.min(1440 - Math.round(durationMs / 60000), snapped));
        const newStart = addMinutesToLocal(targetDate, startMinute, tz);
        const newEndMs = startMinute + Math.round(durationMs / 60000) >= 1440 ? addMinutesToLocal(targetDate, 1439, tz).ms + 60000 : newStart.ms + durationMs;
        void moveItem(kind, id, newStart.ms, newEndMs);
      } else {
        const snapped = Math.round(pointerMinute / snap) * snap;
        const endMinute = Math.max(meta.startMinute + snap, Math.min(1440, snapped));
        const newEndMs = endMinute >= 1440 ? addMinutesToLocal(targetDate, 1439, tz).ms + 60000 : addMinutesToLocal(targetDate, endMinute, tz).ms;
        void moveItem(kind, id, meta.startMs, newEndMs, true);
      }
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const allDayChips: ReactNode[] = [];
  for (const day of gridDays) {
    for (const overlay of overlays) {
      if (overlay.start.slice(0, 10) === day) {
        allDayChips.push(
          <span key={`${overlay.id}-${day}`} className="row">
            <span className="muted" data-fmt="">
              {shortDate(day)}
            </span>
            {monthChip(overlay.title, overlay.color, "overlay", overlay.id, day)}
          </span>,
        );
      }
    }
    for (const task of visibleTasks) {
      if (task.dueDate === day) {
        allDayChips.push(
          <span key={`task-${task.id}-${day}`} className="row">
            <span className="muted" data-fmt="">
              {shortDate(day)}
            </span>
            {monthChip(task.title, task.color, "task", task.id, day)}
          </span>,
        );
      }
    }
    for (const event of visibleEvents) {
      if (event.allDay && localParts(event.start, tz).date === day) {
        allDayChips.push(
          <span key={`event-${event.id}-${day}`} className="row">
            <span className="muted" data-fmt="">
              {shortDate(day)}
            </span>
            {monthChip(event.title, eventColor(event), "event", event.id, day, Date.parse(event.start), Date.parse(event.end))}
          </span>,
        );
      }
    }
  }

  // ---- agenda view
  const agendaGroups = useMemo(() => {
    const groups = new Map<string, { key: string; order: number; node: ReactNode; onClick: () => void }[]>();
    const add = (day: string, key: string, order: number, node: ReactNode, onClick: () => void) => {
      const list = groups.get(day) ?? [];
      list.push({ key, order, node, onClick });
      groups.set(day, list);
    };
    for (const overlay of overlays) {
      const day = overlay.start.slice(0, 10);
      add(
        day,
        overlay.id,
        0,
        <Row>
          <Badge tone="info">{overlay.type === "holiday" ? t("Holiday") : t("Time Off")}</Badge>
          <Data>{overlay.title}</Data>
        </Row>,
        () => setSelected({ kind: "overlay", id: overlay.id }),
      );
    }
    for (const task of visibleTasks) {
      add(
        task.dueDate,
        `task-${task.id}`,
        0,
        <Row>
          <Badge tone="warn">{t("Task")}</Badge>
          <Data>{task.title}</Data>
        </Row>,
        () => setSelected({ kind: "task", id: task.id }),
      );
    }
    for (const event of visibleEvents) {
      const parts = localParts(event.start, tz);
      add(
        parts.date,
        `event-${event.id}`,
        event.allDay ? 0 : parts.minutes,
        <Row>
          <span className="num" data-fmt="">
            {event.allDay ? t("All day") : timeText(event.start, settings)}
          </span>
          <strong>
            <Data>{event.title}</Data>
          </strong>
          <EventTypeBadge type={event.eventType} />
        </Row>,
        () => setSelected({ kind: "event", id: event.id }),
      );
    }
    for (const entry of visibleEntries) {
      const parts = localParts(entry.start, tz);
      add(
        parts.date,
        `entry-${entry.id}`,
        parts.minutes,
        <Row>
          <span className="num" data-fmt="">
            {timeText(entry.start, settings)}
          </span>
          <strong>
            <Data>{entry.projectName ?? entry.title}</Data>
          </strong>
          <Badge tone={entry.billable ? "good" : "neutral"}>{entry.billable ? t("Billable") : t("Non-billable")}</Badge>
          <Hours seconds={entry.durationSeconds} />
        </Row>,
        () => setSelected({ kind: "entry", id: entry.id }),
      );
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
  }, [overlays, visibleTasks, visibleEvents, visibleEntries, tz, settings]);

  // ---- keyboard shortcuts of the old timer calendar
  const keysRef = useRef({ goToday, move, changeView, clearFilters, openCreateEntry, date });
  keysRef.current = { goToday, move, changeView, clearFilters, openCreateEntry, date };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if (isTyping(e.target)) return;
      if (document.querySelector("dialog[open]")) return;
      const key = e.key.toLowerCase();
      const current = keysRef.current;
      if (key === "t") current.goToday();
      else if (key === "n") current.move(1);
      else if (key === "p") current.move(-1);
      else if (key === "arrowleft") {
        e.preventDefault();
        current.move(-1);
      } else if (key === "arrowright") {
        e.preventDefault();
        current.move(1);
      } else if (key === "d") current.changeView("day");
      else if (key === "w") current.changeView("week");
      else if (key === "m") current.changeView("month");
      else if (key === "a") current.changeView("agenda");
      else if (key === "f") {
        e.preventDefault();
        projectFilterRef.current?.focus();
      } else if (key === "c") {
        if (e.shiftKey) current.clearFilters();
        else {
          const now = localParts(new Date().toISOString(), tz);
          current.openCreateEntry(now.date, hhmm(now.minutes));
        }
      }
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [tz]);

  // ---- titles and day context
  const dayHours = range.kind === "day" ? visibleEntries.filter((entry) => localParts(entry.start, tz).date === range.start).reduce((sum, entry) => sum + entry.durationHours, 0) : 0;
  const capacityPercent = Math.min(100, (dayHours / 8) * 100);
  const rangeTitle =
    range.kind === "day"
      ? longDate(range.start)
      : range.kind === "week"
        ? `${shortDate(range.start)} – ${shortDate(range.endDate)}, ${range.endDate.slice(0, 4)}`
        : monthTitle(range.start);

  // ---- entries for the detail dialogs
  const selectedEvent = selected?.kind === "event" ? data?.events.find((e) => e.id === selected.id) : undefined;
  const selectedEntry = selected?.kind === "entry" ? data?.time_entries.find((e) => e.id === selected.id) : undefined;
  const selectedTask = selected?.kind === "task" ? data?.tasks.find((task) => task.id === selected.id) : undefined;
  const selectedOverlay = selected?.kind === "overlay" ? overlays.find((o) => o.id === selected.id) : undefined;
  const selectedName = selectedEvent?.title ?? selectedEntry?.title ?? selectedTask?.title ?? selectedOverlay?.title ?? "";

  const shiftEventDay = async (event: Event, days: number) => {
    const start = localParts(event.start, tz);
    const durationMs = Math.max(60000, Date.parse(event.end) - Date.parse(event.start));
    const newStart = zonedMs(addDays(start.date, days), start.time, tz);
    await moveItem("event", event.id, newStart, newStart + durationMs);
  };
  const resizeEventEnd = async (event: Event, minutes: number) => {
    const newEnd = Date.parse(event.end) + minutes * 60000;
    if (newEnd <= Date.parse(event.start)) return;
    await moveItem("event", event.id, Date.parse(event.start), newEnd, true);
  };

  const taskOptionsForFilter: Option[] = (options?.tasks ?? [])
    .filter((task) => !projectFilter || String(task.project_id) === projectFilter)
    .map((task) => ({ value: String(task.id), label: task.name }));

  return (
    <Stack gap="large">
      <PageHead
        title={t("Calendar")}
        sub={t("View and manage your events, tasks, and time entries")}
        actions={
          <>
            <LinkButton to={`/calendar/new?date=${date}`} variant="primary">
              {t("New Event")}
            </LinkButton>
            <Button onClick={() => setRecurringOpen(true)}>{t("Recurring")}</Button>
            <Menu
              label={t("Export")}
              items={[
                { label: t("iCal Format"), onSelect: () => window.location.assign(exportUrl("ical")) },
                { label: t("CSV Format"), onSelect: () => window.location.assign(exportUrl("csv")) },
              ]}
            />
          </>
        }
      />

      <ErrorBox error={optionsQuery.error ?? dataQuery.error} retry={() => void dataQuery.refetch()} />

      <Card>
        <Stack>
          <Row between>
            <Row>
              {(["day", "week", "month", "agenda"] as const).map((id) => (
                <Button
                  key={id}
                  small
                  variant={view === id ? "primary" : "plain"}
                  aria-pressed={view === id}
                  onClick={() => changeView(id)}
                >
                  {id === "day" ? t("Day") : id === "week" ? t("Week") : id === "month" ? t("Month") : t("Agenda")}
                </Button>
              ))}
            </Row>
            <Row>
              <span className="muted">{t("Total Hours:")}</span>
              <strong>
                <Hours hours={totalHours} />
              </strong>
            </Row>
          </Row>
          <CalendarNav title={rangeTitle} onPrevious={() => move(-1)} onNext={() => move(1)} onToday={goToday} />

          <Row>
            <select
              ref={projectFilterRef}
              aria-label={t("Project")}
              value={projectFilter}
              onChange={(e) => {
                setProjectFilter(e.target.value);
                setTaskFilter("");
              }}
            >
              <option value="">{t("All Projects")}</option>
              {options?.projects.map((project) => (
                <option key={project.id} value={String(project.id)}>
                  {project.client_name ? `${project.name} (${project.client_name})` : project.name}
                </option>
              ))}
            </select>
            <select
              aria-label={t("Task")}
              value={taskFilter}
              disabled={!projectFilter}
              title={projectFilter ? undefined : t("Choose a project first")}
              onChange={(e) => setTaskFilter(e.target.value)}
            >
              <option value="">{t("All Tasks")}</option>
              {taskOptionsForFilter.map((option) => (
                <option key={option.value} value={String(option.value)}>
                  {option.label}
                </option>
              ))}
            </select>
            <input
              type="text"
              aria-label={t("Tags")}
              placeholder={t("Filter by tags...")}
              value={tagsFilter}
              onChange={(e) => setTagsFilter(e.target.value)}
            />
            <Button
              small
              variant={billableOnly ? "primary" : "plain"}
              aria-pressed={billableOnly}
              onClick={() => setBillableOnly(!billableOnly)}
            >
              {t("Billable Only")}
            </Button>
            <Button small onClick={clearFilters}>
              {t("Clear")}
            </Button>
            <select aria-label={t("Assign to project for new events")} value={assignProject} onChange={(e) => setAssignProject(e.target.value)}>
              <option value="">{t("Assign to project for new events...")}</option>
              {options?.projects.map((project) => (
                <option key={project.id} value={String(project.id)}>
                  {project.client_name ? `${project.name} (${project.client_name})` : project.name}
                </option>
              ))}
            </select>
          </Row>

          <div className="checks">
            <label className="check">
              <input type="checkbox" checked={showEvents} onChange={(e) => setShowEvents(e.target.checked)} />
              <span>{t("Events")}</span>
            </label>
            <label className="check">
              <input type="checkbox" checked={showTasks} onChange={(e) => setShowTasks(e.target.checked)} />
              <span>{t("Tasks")}</span>
            </label>
            <label className="check">
              <input type="checkbox" checked={showEntries} onChange={(e) => setShowEntries(e.target.checked)} />
              <span>{t("Time Entries")}</span>
            </label>
            <label className="check">
              <input type="checkbox" checked={showHolidays} onChange={(e) => setShowHolidays(e.target.checked)} />
              <span>{t("Holidays")}</span>
            </label>
            <label className="check">
              <input type="checkbox" checked={showTimeOff} onChange={(e) => setShowTimeOff(e.target.checked)} />
              <span>{t("Time Off")}</span>
            </label>
          </div>

          <Row>
            <span className="muted">{t("Calendar colors")}</span>
            <label className="cal-color">
              <span>{t("Events")}</span>
              <input type="color" aria-label={t("Events color")} value={colorEvents} onChange={(e) => setColorEvents(e.target.value)} />
            </label>
            <label className="cal-color">
              <span>{t("Tasks")}</span>
              <input type="color" aria-label={t("Tasks color")} value={colorTasks} onChange={(e) => setColorTasks(e.target.value)} />
            </label>
            <label className="cal-color">
              <span>{t("Time Entries")}</span>
              <input type="color" aria-label={t("Time Entries color")} value={colorEntries} onChange={(e) => setColorEntries(e.target.value)} />
            </label>
            <Button small variant="primary" onClick={() => void saveColors()}>
              {t("Save")}
            </Button>
          </Row>
          <div className="cal-legend">
            <span className="muted">{t("Legend")}:</span>
            <span className="row">
              <span className="cal-swatch" style={{ background: colorEvents }} aria-hidden="true" />
              {t("Events")}
            </span>
            <span className="row">
              <span className="cal-swatch" style={{ background: colorTasks }} aria-hidden="true" />
              {t("Tasks")}
            </span>
            <span className="row">
              <span className="cal-swatch" style={{ background: colorEntries }} aria-hidden="true" />
              {t("Time Entries")}
            </span>
            <span className="row">
              <span className="cal-swatch" style={{ background: colors.holiday }} aria-hidden="true" />
              {t("Holidays")}
            </span>
            <span className="row">
              <span className="cal-swatch" style={{ background: colors.time_off }} aria-hidden="true" />
              {t("Time Off")}
            </span>
          </div>
        </Stack>
      </Card>

      {range.kind === "day" && (
        <Card title={t("Daily capacity")}>
          <Row between>
            <span data-fmt="">
              {dayHours.toFixed(1)} h / 8 h ({Math.round(capacityPercent)}%)
            </span>
            <span className="grow" />
          </Row>
          <Progress
            value={capacityPercent}
            label={t("Daily capacity")}
            tone={capacityPercent < 90 ? "info" : capacityPercent < 100 ? "warn" : "bad"}
          />
        </Card>
      )}

      {dataQuery.isPending && <Loading />}

      {data &&
        view === "month" && (
          <Card>
            <div
              ref={monthWrapRef}
              className="cal-month"
              onDragOver={(e) => e.preventDefault()}
              onDrop={(e) => void onMonthDrop(e)}
            >
              <MonthGrid month={date.slice(0, 7)} day={monthDay} onPick={(picked) => void navigate(`/calendar/new?date=${picked}`)} />
            </div>
          </Card>
        )}

      {data && (view === "week" || view === "day") && (
        <Stack>
          {allDayChips.length > 0 && (
            <Card title={t("All day and tasks")}>
              <div className="row">{allDayChips}</div>
            </Card>
          )}
          <div ref={gridWrapRef} onPointerDown={onGridPointerDown}>
            <TimeGrid
              days={gridDays}
              blocks={blocks}
              onSlot={(day, minute) => {
                const when = addMinutesToLocal(day, minute, tz);
                openCreateEntry(when.date, when.time);
              }}
            />
          </div>
        </Stack>
      )}

      {data && view === "agenda" && (
        <Card>
          {!agendaGroups.length ? (
            <EmptyState title={t("No events in this period")} text={t("Add an event or choose another day.")} />
          ) : (
            <Stack>
              {agendaGroups.map(([day, rows]) => (
                <section key={day}>
                  <h3 data-fmt="">{groupDate(day)}</h3>
                  <div className="cal-day-list">
                    {rows
                      .sort((a, b) => a.order - b.order || a.key.localeCompare(b.key))
                      .map((row) => (
                        <button key={row.key} type="button" className="cal-chip cal-day-row" onClick={row.onClick}>
                          {row.node}
                        </button>
                      ))}
                  </div>
                </section>
              ))}
            </Stack>
          )}
        </Card>
      )}

      {/* ---- detail dialogs */}
      <Dialog
        open={Boolean(selected)}
        title={
          selectedEvent
            ? t("Event Details")
            : selectedEntry
              ? t("Time Entry Details")
              : selectedTask
                ? t("Task")
                : selectedOverlay?.type === "holiday"
                  ? t("Holiday")
                  : t("Time Off")
        }
        onClose={() => setSelected(null)}
        actions={
          selectedEvent ? (
            <>
              <LinkButton small to={`/calendar/${selectedEvent.id}`}>
                {t("Go to all details")}
              </LinkButton>
              <LinkButton small to={`/calendar/${selectedEvent.id}/edit`} variant="primary">
                {t("Edit")}
              </LinkButton>
              <Button small variant="danger" onClick={() => setAskingDelete(true)}>
                {t("Delete")}
              </Button>
            </>
          ) : selectedEntry ? (
            <>
              <LinkButton small to={`/time-entries/${selectedEntry.id}`}>
                {t("Go to all details")}
              </LinkButton>
              <LinkButton small to={`/time-entries/${selectedEntry.id}/edit`} variant="primary">
                {t("Edit")}
              </LinkButton>
              <Button
                small
                onClick={() => {
                  const entry = selectedEntry;
                  setSelected(null);
                  setDuplicateEntry(entry);
                }}
              >
                {t("Duplicate")}
              </Button>
              <Button small variant="danger" onClick={() => setAskingDelete(true)}>
                {t("Delete")}
              </Button>
            </>
          ) : selectedTask ? (
            <LinkButton small to={`/tasks/${selectedTask.id}`} variant="primary">
              {t("Go to all details")}
            </LinkButton>
          ) : (
            <Button small onClick={() => setSelected(null)}>
              {t("Close")}
            </Button>
          )
        }
      >
        {selectedEvent && (
          <Stack>
            <Facts
              items={[
                [
                  t("Date & Time"),
                  selectedEvent.allDay ? (
                    <span>
                      <DateText value={localParts(selectedEvent.start, tz).date} />
                      {localParts(selectedEvent.start, tz).date !== localParts(selectedEvent.end, tz).date && (
                        <>
                          {" – "}
                          <DateText value={localParts(selectedEvent.end, tz).date} />
                        </>
                      )}{" "}
                      <Badge tone="info">{t("All Day")}</Badge>
                    </span>
                  ) : (
                    <span>
                      <DateText value={selectedEvent.start} />
                      {" – "}
                      <DateText value={selectedEvent.end} />
                    </span>
                  ),
                ],
                [
                  t("Duration"),
                  <Hours seconds={Math.max(0, Math.round((Date.parse(selectedEvent.end) - Date.parse(selectedEvent.start)) / 1000))} />,
                ],
                [t("Type"), <EventTypeBadge type={selectedEvent.eventType} />],
                ...(selectedEvent.location ? [[t("Location"), <Data>{selectedEvent.location}</Data>] as [string, ReactNode]] : []),
                ...(selectedEvent.description
                  ? [[t("Description"), <span style={{ whiteSpace: "pre-wrap" }}><Data>{selectedEvent.description}</Data></span>] as [string, ReactNode]]
                  : []),
                ...(selectedEvent.projectId
                  ? [[t("Project"), <Data>{options?.projects.find((p) => p.id === selectedEvent.projectId)?.name ?? String(selectedEvent.projectId)}</Data>] as [string, ReactNode]]
                  : []),
                ...(selectedEvent.taskId
                  ? [[t("Task"), <Data>{options?.tasks.find((task) => task.id === selectedEvent.taskId)?.name ?? String(selectedEvent.taskId)}</Data>] as [string, ReactNode]]
                  : []),
                ...(selectedEvent.reminderMinutes !== null
                  ? [[t("Reminder"), reminderText(selectedEvent.reminderMinutes)] as [string, ReactNode]]
                  : []),
                ...(selectedEvent.isPrivate ? [[t("Privacy"), <Badge tone="neutral">{t("Private")}</Badge>] as [string, ReactNode]] : []),
              ]}
            />
            <Row>
              <Button small onClick={() => void shiftEventDay(selectedEvent, -1)}>
                {t("Earlier day")}
              </Button>
              <Button small onClick={() => void shiftEventDay(selectedEvent, 1)}>
                {t("Later day")}
              </Button>
              <Button small onClick={() => void resizeEventEnd(selectedEvent, -(data?.snapMinutes ?? 15))}>
                {t("Shorter")}
              </Button>
              <Button small onClick={() => void resizeEventEnd(selectedEvent, data?.snapMinutes ?? 15)}>
                {t("Longer")}
              </Button>
            </Row>
          </Stack>
        )}
        {selectedEntry && (
          <Facts
            items={[
              [t("Project"), selectedEntry.projectName ? <Data>{selectedEntry.projectName}</Data> : <span className="muted">—</span>],
              ...(selectedEntry.taskName ? [[t("Task"), <Data>{selectedEntry.taskName}</Data>] as [string, ReactNode]] : []),
              [t("Start"), <DateText value={selectedEntry.start} />],
              [
                t("End"),
                selectedEntry.isRunning ? <Badge tone="good">{t("Running")}</Badge> : <DateText value={selectedEntry.end} />,
              ],
              [t("Duration"), <Hours seconds={selectedEntry.durationSeconds} />],
              ...(selectedEntry.notes ? [[t("Notes"), <Data>{selectedEntry.notes}</Data>] as [string, ReactNode]] : []),
              ...(selectedEntry.tags ? [[t("Tags"), <Data>{selectedEntry.tags}</Data>] as [string, ReactNode]] : []),
              [t("Billable"), <Badge tone={selectedEntry.billable ? "good" : "neutral"}>{selectedEntry.billable ? t("Yes") : t("No")}</Badge>],
              [t("Source"), sourceLabel(selectedEntry.source)],
            ]}
          />
        )}
        {selectedTask && (
          <Facts
            items={[
              [t("Title"), <Data>{selectedTask.title}</Data>],
              [t("Due"), <DateText value={selectedTask.dueDate} />],
              [t("Status"), <Data>{selectedTask.status}</Data>],
              [t("Priority"), <Data>{selectedTask.priority}</Data>],
              [
                t("Project"),
                <Data>{options?.projects.find((p) => p.id === selectedTask.projectId)?.name ?? String(selectedTask.projectId)}</Data>,
              ],
            ]}
          />
        )}
        {selectedOverlay && (
          <Facts
            items={[
              [t("Title"), <Data>{selectedOverlay.title}</Data>],
              [t("Date"), <DateText value={selectedOverlay.start.slice(0, 10)} />],
              ...(selectedOverlay.status ? [[t("Status"), <Data>{selectedOverlay.status}</Data>] as [string, ReactNode]] : []),
              ...(selectedOverlay.region ? [[t("Region"), <Data>{selectedOverlay.region}</Data>] as [string, ReactNode]] : []),
            ]}
          />
        )}
      </Dialog>

      <ConfirmDelete
        open={askingDelete}
        title={selected?.kind === "entry" ? t("Delete Entry") : t("Delete Event")}
        lost={
          selected?.kind === "entry"
            ? t("The entry “{name}” will be deleted. This cannot be undone.", { name: selectedName })
            : t("The event “{name}” will be deleted. This cannot be undone.", { name: selectedName })
        }
        label={t("Delete")}
        onClose={() => setAskingDelete(false)}
        onDelete={deleteSelected}
      />

      {createEntry && options && (
        <CreateEntryDialog
          key={createEntry.key}
          initial={createEntry}
          options={options}
          onClose={() => setCreateEntry(null)}
          onDone={refresh}
        />
      )}
      {duplicateEntry && (
        <DuplicateDialog entry={duplicateEntry} onClose={() => setDuplicateEntry(null)} onDone={refresh} />
      )}
      <RecurringDialog open={recurringOpen} onClose={() => setRecurringOpen(false)} />
    </Stack>
  );
}
