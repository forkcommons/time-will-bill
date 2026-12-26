// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  CalendarEntry,
  CalendarOverlay,
  CalendarTask,
  DataReply,
  Event,
  OptionsReply,
  RecurringBlock,
  TypeColors,
} from "./types/index.ts";

const pad = (n: number) => String(n).padStart(2, "0");
const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);
const at = (date: string, hour: number) => `${date}T${pad(hour)}:00:00Z`;

export function mock(): MockRoute[] {
  const todayStr = day(0);
  let typeColors: TypeColors = {
    event: "#2563eb",
    task: "#b45309",
    time_entry: "#047857",
    time_entry_running: "#0e7490",
    holiday: "#9333ea",
    time_off: "#ec4899",
  };
  let settings = {
    calendar_color_events: "",
    calendar_color_tasks: "",
    calendar_color_time_entries: "",
    calendar_default_view: "",
  };
  let nextEvent = 3;
  const stamp = `${todayStr}T08:00:00Z`;
  const makeEvent = (id: number, title: string, start: string, end: string, extra: Partial<Event> = {}): Event => ({
    id,
    userId: 1,
    title,
    description: "Talk about the plan and the next steps",
    start,
    end,
    allDay: false,
    location: "Room 2",
    eventType: "meeting",
    projectId: 1,
    taskId: 1,
    clientId: 1,
    isRecurring: false,
    recurrenceRule: null,
    recurrenceEndDate: null,
    parentEventId: null,
    reminderMinutes: 15,
    color: null,
    isPrivate: false,
    createdAt: stamp,
    updatedAt: stamp,
    ...extra,
  });
  let events: Event[] = [
    makeEvent(1, "Team meeting", at(todayStr, 9), at(todayStr, 10)),
    makeEvent(2, "Client review", at(day(1), 14), at(day(1), 15), { eventType: "appointment", projectId: null, taskId: null }),
  ];

  const options = (): OptionsReply => ({
    projects: [{ id: 1, name: "Example project", client_id: 1, client_name: "Example Client", billable: true, client_billable: true }],
    clients: [{ id: 1, name: "Example Client" }],
    tasks: [
      { id: 1, name: "Design", project_id: 1, status: "in_progress" },
      { id: 2, name: "Review", project_id: 1, status: "todo" },
    ],
    snapMinutes: 15,
    typeColors,
    defaultView: settings.calendar_default_view,
    eventTypes: ["event", "meeting", "appointment", "reminder", "deadline"],
    reminderChoices: [5, 15, 30, 60, 1440],
  });

  const tasks: CalendarTask[] = [
    { id: 1, title: "Design", description: "The first pass", dueDate: todayStr, status: "in_progress", priority: "high", projectId: 1, type: "task", color: typeColors.task },
  ];
  const entries: CalendarEntry[] = [
    {
      id: 1,
      title: "Time: Example project",
      start: at(todayStr, 11),
      end: at(todayStr, 12),
      projectId: 1,
      taskId: 1,
      notes: "Working on the plan",
      tags: "review",
      source: "manual",
      billable: true,
      type: "time_entry",
      color: typeColors.time_entry,
      durationHours: 1,
      durationSeconds: 3600,
      projectName: "Example project",
      taskName: "Design",
      clientName: "Example Client",
    },
  ];
  const holidays: CalendarOverlay[] = [
    {
      id: `holiday_1_${todayStr}`,
      title: "Founders Day",
      start: at(todayStr, 0),
      end: at(day(1), 0),
      allDay: true,
      color: typeColors.holiday,
      type: "holiday",
      itemType: "holiday",
      holidayId: 1,
    },
  ];
  const timeOff: CalendarOverlay[] = [
    {
      id: `time_off_1_${day(2)}`,
      title: "Annual leave",
      start: at(day(2), 0),
      end: at(day(3), 0),
      allDay: true,
      color: typeColors.time_off,
      type: "time_off",
      itemType: "time_off",
      requestId: 1,
      status: "approved",
      leaveType: "Annual leave",
    },
  ];
  const blocks: RecurringBlock[] = [
    {
      id: 1,
      user_id: 1,
      project_id: 1,
      task_id: 1,
      name: "Morning design",
      recurrence: "weekly",
      weekdays: "mon,wed",
      start_time_local: "09:00",
      end_time_local: "11:00",
      starts_on: null,
      ends_on: null,
      is_active: true,
      notes: null,
      tags: null,
      billable: true,
      last_generated_at: null,
      created_at: stamp,
      updated_at: stamp,
      project_name: "Example project",
      task_name: "Design",
    },
  ];
  const find = (id: string | undefined) => events.find((e) => e.id === Number(id));
  const missing = () => problem(404, "Calendar event not found");

  const fromSession = (body: Record<string, unknown>, existing?: Event): Event => {
    const base = existing ?? makeEvent(nextEvent++, "", at(todayStr, 9), at(todayStr, 10));
    const text = (value: unknown, fallback: string) => (typeof value === "string" ? value : fallback);
    const num = (value: unknown) => (value === null || value === undefined || value === "" ? null : Number(value));
    return {
      ...base,
      title: text(body.title, base.title),
      description: body.description === null ? null : text(body.description, base.description ?? ""),
      start: text(body.start, base.start),
      end: text(body.end, base.end),
      allDay: typeof body.allDay === "boolean" ? body.allDay : base.allDay,
      location: body.location === null ? null : text(body.location, base.location ?? ""),
      eventType: text(body.eventType, base.eventType),
      projectId: body.projectId !== undefined ? num(body.projectId) : base.projectId,
      taskId: body.taskId !== undefined ? num(body.taskId) : base.taskId,
      clientId: body.clientId !== undefined ? num(body.clientId) : base.clientId,
      reminderMinutes: body.reminderMinutes !== undefined ? num(body.reminderMinutes) : base.reminderMinutes,
      color: body.color === null ? null : text(body.color, base.color ?? "#2563eb"),
      isPrivate: typeof body.isPrivate === "boolean" ? body.isPrivate : base.isPrivate,
      isRecurring: typeof body.isRecurring === "boolean" ? body.isRecurring : base.isRecurring,
      recurrenceRule: body.recurrenceRule === undefined ? base.recurrenceRule : text(body.recurrenceRule, "") || null,
      recurrenceEndDate: body.recurrenceEndDate === undefined ? base.recurrenceEndDate : (body.recurrenceEndDate as string | null),
      updatedAt: new Date().toISOString().slice(0, 19) + "Z",
    };
  };
  const fromV1 = (body: Record<string, unknown>, existing?: Event): Event => {
    const base = existing ?? makeEvent(nextEvent++, "", at(todayStr, 9), at(todayStr, 10));
    const text = (value: unknown, fallback: string) => (typeof value === "string" ? value : fallback);
    const num = (value: unknown) => (value === null || value === undefined || value === "" ? null : Number(value));
    return {
      ...base,
      title: text(body.title, base.title),
      description: body.description === null ? null : text(body.description, base.description ?? ""),
      start: text(body.start_time, base.start),
      end: text(body.end_time, base.end),
      allDay: typeof body.all_day === "boolean" ? body.all_day : base.allDay,
      location: body.location === null ? null : text(body.location, base.location ?? ""),
      eventType: text(body.event_type, base.eventType),
      projectId: body.project_id !== undefined ? num(body.project_id) : base.projectId,
      taskId: body.task_id !== undefined ? num(body.task_id) : base.taskId,
      clientId: body.client_id !== undefined ? num(body.client_id) : base.clientId,
      reminderMinutes: body.reminder_minutes !== undefined ? num(body.reminder_minutes) : base.reminderMinutes,
      color: body.color === null ? null : text(body.color, base.color ?? "#2563eb"),
      isPrivate: typeof body.is_private === "boolean" ? body.is_private : base.isPrivate,
      updatedAt: new Date().toISOString().slice(0, 19) + "Z",
    };
  };

  return [
    ["GET", "/api/v1/calendar/options", () => ok(options())],
    ["GET", "/api/v1/calendar/recurring-blocks", () => ok({ blocks })],
    ["GET", "/api/calendar/data", () => {
      const reply: DataReply = {
        events,
        tasks,
        time_entries: entries.map((entry) => ({
          ...entry,
          color: entry.isRunning ? typeColors.time_entry_running : typeColors.time_entry,
        })),
        holidays: holidays.map((h) => ({ ...h, color: typeColors.holiday })),
        time_off: timeOff,
        typeColors,
        snapMinutes: 15,
      };
      return ok(reply);
    }],
    ["GET", "/api/v1/settings/calendar", () => ok(settings)],
    ["PUT", "/api/v1/settings/calendar", ({ body }) => {
      const input = body as Partial<typeof settings>;
      settings = { ...settings, ...input };
      if (input.calendar_color_events) typeColors = { ...typeColors, event: input.calendar_color_events };
      if (input.calendar_color_tasks) typeColors = { ...typeColors, task: input.calendar_color_tasks };
      if (input.calendar_color_time_entries) typeColors = { ...typeColors, time_entry: input.calendar_color_time_entries };
      return ok(settings);
    }],
    ["GET", "/api/v1/calendar/events/:id", ({ params }) => {
      const event = find(params.id);
      if (!event) return missing();
      return ok({ event });
    }],
    ["POST", "/api/v1/calendar/events", ({ body }) => {
      const event = fromV1(body as Record<string, unknown>);
      events = [...events, event];
      return ok({ message: "Event created successfully", event }, 201);
    }],
    ["PUT", "/api/v1/calendar/events/:id", ({ params, body }) => {
      const event = find(params.id);
      if (!event) return missing();
      const changed = fromV1(body as Record<string, unknown>, event);
      events = events.map((e) => (e.id === changed.id ? changed : e));
      return ok({ message: "Event updated successfully", event: changed });
    }],
    ["PATCH", "/api/v1/calendar/events/:id", ({ params, body }) => {
      const event = find(params.id);
      if (!event) return missing();
      const changed = fromV1(body as Record<string, unknown>, event);
      events = events.map((e) => (e.id === changed.id ? changed : e));
      return ok({ message: "Event updated successfully", event: changed });
    }],
    ["DELETE", "/api/v1/calendar/events/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      events = events.filter((e) => e.id !== Number(params.id));
      return ok({ message: "Event deleted successfully" });
    }],
    ["GET", "/api/calendar/events/:id", ({ params }) => {
      const event = find(params.id);
      if (!event) return missing();
      return ok(event);
    }],
    ["POST", "/api/calendar/events", ({ body }) => {
      const event = fromSession(body as Record<string, unknown>);
      events = [...events, event];
      return ok({ success: true, event, message: "Event created successfully" }, 201);
    }],
    ["PUT", "/api/calendar/events/:id", ({ params, body }) => {
      const event = find(params.id);
      if (!event) return missing();
      const changed = fromSession(body as Record<string, unknown>, event);
      events = events.map((e) => (e.id === changed.id ? changed : e));
      return ok({ success: true, event: changed, message: "Event updated successfully" });
    }],
    ["DELETE", "/api/calendar/events/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      events = events.filter((e) => e.id !== Number(params.id));
      return ok({ success: true, message: "Event deleted successfully" });
    }],
    ["POST", "/api/calendar/events/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      events = events.filter((e) => e.id !== Number(params.id));
      return ok({ success: true, message: "Event deleted successfully" });
    }],
    ["POST", "/api/calendar/events/:id/move", ({ params, body }) => {
      const event = find(params.id);
      if (!event) return missing();
      const input = body as { start: string; end: string };
      const changed = { ...event, start: input.start, end: input.end };
      events = events.map((e) => (e.id === changed.id ? changed : e));
      return ok({ success: true, event: changed, message: "Event moved successfully" });
    }],
    ["POST", "/api/calendar/events/:id/resize", ({ params, body }) => {
      const event = find(params.id);
      if (!event) return missing();
      const input = body as { start?: string; end?: string };
      const changed = {
        ...event,
        start: input.start ?? event.start,
        end: input.end ?? event.end,
      };
      events = events.map((e) => (e.id === changed.id ? changed : e));
      return ok({ success: true, event: changed, message: "Event resized successfully" });
    }],
  ];
}
