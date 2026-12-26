// New and edit an event: title, day and time, type, links, reminder, colour and repeat.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams, useSearchParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useSettings,
  useToast,
  type Field,
  type Option,
  type Values,
} from "../../kit";
import { formatDate, today } from "../../kit/format.ts";
import { calendarApi, eventFormValues, iso, sessionEvents, zonedMs } from "./parts.tsx";
import type { Event, OptionsReply } from "./types/index.ts";

const TYPE_KEYS: Record<string, string> = {
  event: "Event",
  meeting: "Meeting",
  appointment: "Appointment",
  reminder: "Reminder",
  deadline: "Deadline",
};

const REMINDER_KEYS: Record<number, string> = {
  5: "5 minutes before",
  15: "15 minutes before",
  30: "30 minutes before",
  60: "1 hour before",
  1440: "1 day before",
};

function addHour(time: string): string {
  const [h, m] = time.split(":").map(Number);
  const total = Math.min(23 * 60 + 59, (h ?? 0) * 60 + (m ?? 0) + 60);
  return `${String(Math.floor(total / 60)).padStart(2, "0")}:${String(total % 60).padStart(2, "0")}`;
}

export default function EventForm() {
  const params = useParams();
  const [query] = useSearchParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const editing = Boolean(params.id);
  const options = useQuery({ queryKey: ["calendar", "options"], queryFn: () => api.get<OptionsReply>(`${calendarApi}/options`) });
  const eventQuery = useQuery({
    queryKey: ["calendar", "event", params.id],
    queryFn: () => api.get<{ event: Event }>(`${calendarApi}/events/${params.id}`),
    enabled: editing,
  });

  if (options.isPending || (editing && eventQuery.isPending)) return <Loading />;
  if (options.error ?? eventQuery.error) return <ErrorBox error={options.error ?? eventQuery.error} />;
  const data = options.data!;
  const event = eventQuery.data?.event;

  const todayDate = today(settings.timezone);
  const initialDate = query.get("date") || todayDate;
  const initialTime = query.get("time") || "09:00";
  const values: Values = event
    ? eventFormValues(event, settings)
    : {
        title: "",
        description: "",
        startDate: initialDate,
        startTime: initialTime,
        endDate: initialDate,
        endTime: addHour(initialTime),
        allDay: false,
        location: "",
        eventType: "event",
        projectId: "",
        taskId: "",
        clientId: "",
        reminderMinutes: "",
        color: data.typeColors.event,
        isPrivate: false,
        isRecurring: false,
        recurrenceRule: "",
        recurrenceEndDate: "",
      };

  const projectOptions: Option[] = data.projects.map((p) => ({
    value: String(p.id),
    label: p.client_name ? `${p.name} (${p.client_name})` : p.name,
  }));
  const tasks = editing ? data.tasks : data.tasks.filter((task) => task.status === "in_progress");
  const taskOptions: Option[] = tasks.map((task) => ({ value: String(task.id), label: task.name }));
  const clientOptions: Option[] = data.clients.map((c) => ({ value: String(c.id), label: c.name }));
  const typeOptions: Option[] = data.eventTypes.map((type) => ({
    value: type,
    label: TYPE_KEYS[type] ? t(TYPE_KEYS[type]!) : type,
  }));
  const reminderOptions: Option[] = data.reminderChoices.map((minutes) => ({
    value: String(minutes),
    label: REMINDER_KEYS[minutes] ? t(REMINDER_KEYS[minutes]!) : String(minutes),
  }));

  const fields: Field[] = [
    { name: "title", label: t("Title"), type: "text", required: true, maxLength: 200 },
    { name: "description", label: t("Description"), type: "textarea" },
    { name: "startDate", label: t("Start Date"), type: "date", required: true },
    { name: "startTime", label: t("Start Time"), type: "time", showIf: (v) => !v.allDay },
    { name: "endDate", label: t("End Date"), type: "date", required: true },
    { name: "endTime", label: t("End Time"), type: "time", showIf: (v) => !v.allDay },
    { name: "allDay", label: t("All Day Event"), type: "switch" },
    { name: "location", label: t("Location"), type: "text", maxLength: 200 },
    { name: "eventType", label: t("Event Type"), type: "choice", options: typeOptions },
    { name: "projectId", label: t("Project"), type: "choice", options: projectOptions, placeholder: t("-- None --") },
    { name: "taskId", label: t("Task"), type: "choice", options: taskOptions, placeholder: t("-- None --") },
    { name: "clientId", label: t("Client"), type: "choice", options: clientOptions, placeholder: t("-- None --") },
    { name: "reminderMinutes", label: t("Reminder"), type: "choice", options: reminderOptions, placeholder: t("No reminder") },
    { name: "color", label: t("Color"), type: "color", help: t("Choose a color for this event") },
    { name: "isPrivate", label: t("Private Event"), type: "switch", help: t("Private events are only visible to you") },
    { name: "isRecurring", label: t("This is a recurring event"), type: "switch" },
    {
      name: "recurrenceRule",
      label: t("Recurrence Pattern"),
      type: "text",
      placeholder: "FREQ=WEEKLY;BYDAY=MO,WE,FR",
      help: t("Use RRULE format (e.g., FREQ=WEEKLY;BYDAY=MO,WE,FR)"),
      showIf: (v) => Boolean(v.isRecurring),
    },
    { name: "recurrenceEndDate", label: t("Recurrence End Date"), type: "date", showIf: (v) => Boolean(v.isRecurring) },
  ];

  const submit = async (out: Values) => {
    const allDay = Boolean(out.allDay);
    const startDate = String(out.startDate);
    const endDate = String(out.endDate);
    const startTime = allDay ? "00:00" : String(out.startTime || "00:00");
    const endTime = allDay ? "23:59" : String(out.endTime || "00:00");
    const startMs = zonedMs(startDate, startTime, settings.timezone);
    const endMs = zonedMs(endDate, endTime, settings.timezone);
    if (endMs < startMs) throw t("The end is before the start.");
    const numberOrNull = (value: unknown) => (value === "" || value === null || value === undefined ? null : Number(value));
    const payload = {
      title: String(out.title ?? ""),
      description: String(out.description ?? ""),
      start: iso(startMs),
      end: iso(endMs),
      allDay,
      location: String(out.location ?? ""),
      eventType: String(out.eventType || "event"),
      projectId: numberOrNull(out.projectId),
      taskId: numberOrNull(out.taskId),
      clientId: numberOrNull(out.clientId),
      reminderMinutes: numberOrNull(out.reminderMinutes),
      color: String(out.color || data.typeColors.event),
      isPrivate: Boolean(out.isPrivate),
      isRecurring: Boolean(out.isRecurring),
      recurrenceRule: out.isRecurring ? String(out.recurrenceRule ?? "") : "",
      recurrenceEndDate:
        out.isRecurring && out.recurrenceEndDate
          ? iso(zonedMs(String(out.recurrenceEndDate), "00:00", settings.timezone))
          : null,
    };
    if (editing) {
      await api.put(`${sessionEvents}/${params.id}`, payload);
      toast(t("Event updated successfully"));
    } else {
      await api.post(sessionEvents, payload);
      toast(t("Event created successfully"));
    }
    await client.invalidateQueries({ queryKey: ["calendar"] });
    await navigate(`/calendar?date=${formatDate(startDate, { date_format: "YYYY-MM-DD" })}`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Event") : t("New Event")}
        sub={t("Set the time, the place and the details of the event")}
        back={{ to: "/calendar", label: t("Calendar") }}
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={editing ? t("Update Event") : t("Create Event")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/calendar")}
          onSubmit={submit}
        />
      </Card>
    </Stack>
  );
}
