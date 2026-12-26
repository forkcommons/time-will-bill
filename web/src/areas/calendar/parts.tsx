// Shared pieces of the calendar screens.
import { Badge, Data, t } from "../../kit";
import type { FormatSettings } from "../../kit/format.ts";
import { language } from "../../kit/t.ts";
import type { Event } from "./types/index.ts";

export const calendarApi = "/api/v1/calendar";
export const sessionEvents = "/api/calendar/events";
export const dataApi = "/api/calendar/data";
export const entriesApi = "/api/v1/time-entries";

const locale = () => (language() === "no" ? "nb" : language());

/** The UTC milliseconds of a wall clock date and time in a time zone. */
export function zonedMs(date: string, time: string, timeZone?: string): number {
  const [y, m, d] = date.slice(0, 10).split("-").map(Number);
  const [hh, mm] = time.split(":").map(Number);
  const guess = Date.UTC(y ?? 1970, (m ?? 1) - 1, d ?? 1, hh ?? 0, mm ?? 0, 0);
  if (!timeZone) return guess;
  try {
    const parts = new Intl.DateTimeFormat("en-CA", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hourCycle: "h23",
    }).formatToParts(new Date(guess));
    const get = (type: string) => Number(parts.find((p) => p.type === type)?.value ?? 0);
    const local = Date.UTC(get("year"), get("month") - 1, get("day"), get("hour") % 24, get("minute"), get("second"));
    return guess - (local - guess);
  } catch {
    return guess;
  }
}

/** A UTC instant text "YYYY-MM-DDTHH:MM:SSZ". */
export function iso(ms: number): string {
  return `${new Date(ms).toISOString().slice(0, 19)}Z`;
}

/** Wall clock date, time and minutes of the day of an instant in a time zone. */
export function localParts(instant: string, timeZone?: string): { date: string; time: string; minutes: number; hour: number; minute: number } {
  const when = new Date(instant);
  if (Number.isNaN(when.getTime())) return { date: "", time: "00:00", minutes: 0, hour: 0, minute: 0 };
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: timeZone || undefined,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(when);
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  const hourText = get("hour") === "24" ? "00" : get("hour");
  const hour = Number(hourText);
  const minute = Number(get("minute"));
  return {
    date: `${get("year")}-${get("month")}-${get("day")}`,
    time: `${hourText}:${String(minute).padStart(2, "0")}`,
    minutes: hour * 60 + minute,
    hour,
    minute,
  };
}

/** "09:00" or "9:00 AM", in the time zone and format of the person. */
export function timeText(instant: string, settings: FormatSettings): string {
  const { date, time } = localParts(instant, settings.timezone);
  if (!date) return "";
  if (settings.time_format === "12h") {
    const [h, m] = time.split(":").map(Number);
    const hour = (h ?? 0) % 12 || 12;
    return `${hour}:${String(m ?? 0).padStart(2, "0")} ${(h ?? 0) < 12 ? "AM" : "PM"}`;
  }
  return time;
}

/** The weekday and long date of a day, for the title of the day view. */
export function longDate(date: string): string {
  const when = new Date(`${date.slice(0, 10)}T00:00:00Z`);
  return new Intl.DateTimeFormat(locale(), { weekday: "long", month: "long", day: "numeric", year: "numeric", timeZone: "UTC" }).format(when);
}

/** "Mar 2" without the year, for the week title. */
export function shortDate(date: string): string {
  const when = new Date(`${date.slice(0, 10)}T00:00:00Z`);
  return new Intl.DateTimeFormat(locale(), { month: "short", day: "numeric", timeZone: "UTC" }).format(when);
}

/** The full date of a day, for the agenda headings. */
export function groupDate(date: string): string {
  const when = new Date(`${date.slice(0, 10)}T00:00:00Z`);
  return new Intl.DateTimeFormat(locale(), { weekday: "long", year: "numeric", month: "long", day: "numeric", timeZone: "UTC" }).format(when);
}

const EVENT_TYPE_KEYS: Record<string, string> = {
  event: "Event",
  meeting: "Meeting",
  appointment: "Appointment",
  reminder: "Reminder",
  deadline: "Deadline",
};

export function EventTypeBadge({ type }: { type: string }) {
  const key = EVENT_TYPE_KEYS[type];
  return <Badge tone="info">{key ? t(key) : <Data>{type}</Data>}</Badge>;
}

export function reminderText(minutes: number): string {
  if (minutes < 60) return t("{count} minutes before", { count: minutes });
  if (minutes < 1440) return t("{count} hours before", { count: Math.floor(minutes / 60) });
  return t("{count} days before", { count: Math.floor(minutes / 1440) });
}

export function sourceLabel(source: string): string {
  if (source === "auto") return t("Automatic Timer");
  if (source === "agent") return t("Agent");
  if (source === "api") return t("API");
  return t("Manual Entry");
}

/** The hours and minutes of the wall clock of an event, for the form. */
export function eventFormValues(event: Event, settings: FormatSettings) {
  const start = localParts(event.start, settings.timezone);
  const end = localParts(event.end, settings.timezone);
  const ruleEnd = event.recurrenceEndDate ? localParts(event.recurrenceEndDate, settings.timezone).date : "";
  return {
    title: event.title,
    description: event.description ?? "",
    startDate: start.date,
    startTime: start.time,
    endDate: end.date,
    endTime: end.time,
    allDay: event.allDay,
    location: event.location ?? "",
    eventType: event.eventType,
    projectId: event.projectId === null ? "" : String(event.projectId),
    taskId: event.taskId === null ? "" : String(event.taskId),
    clientId: event.clientId === null ? "" : String(event.clientId),
    reminderMinutes: event.reminderMinutes === null ? "" : String(event.reminderMinutes),
    color: event.color ?? "#2563eb",
    isPrivate: event.isPrivate,
    isRecurring: event.isRecurring,
    recurrenceRule: event.recurrenceRule ?? "",
    recurrenceEndDate: ruleEnd,
  };
}
