import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, t, useToast } from "../../kit";

export const workdayApi = "/api/v1/workday";

export const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);

/** An instant as the wall clock of the person's time zone: "YYYY-MM-DDTHH:MM". */
export function toLocalInput(instant: string | null | undefined, timeZone: string): string {
  if (!instant) return "";
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).formatToParts(new Date(instant));
  const get = (type: string) => parts.find((p) => p.type === type)?.value ?? "";
  return `${get("year")}-${get("month")}-${get("day")}T${get("hour")}:${get("minute")}`;
}

export function splitLocal(value: string | null | undefined): { date: string; time: string } {
  const text = value ?? "";
  const [date, time] = text.split("T");
  return { date: date ?? "", time: (time ?? "").slice(0, 5) };
}

/** The current time, drawn again every `ms`. */
export function useNow(ms = 1000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(timer);
  }, [ms]);
  return now;
}

/** A duration in words for the running clock. */
export function elapsedText(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  if (hours > 0) return t("{hours}h {minutes}m", { hours, minutes });
  if (minutes > 0) return t("{minutes}m {seconds}s", { minutes, seconds: secs });
  return t("{seconds}s", { seconds: secs });
}

/** The clock buttons shared by the widget and the attendance page. */
export function useClockActions() {
  const client = useQueryClient();
  const toast = useToast();
  const run = async (path: string, body: unknown, message: string) => {
    try {
      await api.post(path, body);
      toast(message);
      await client.invalidateQueries({ queryKey: ["workday"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  return {
    start: () => run(`${workdayApi}/start`, {}, t("Workday started")),
    end: () => run(`${workdayApi}/end`, {}, t("Workday ended")),
    endAt: (endTime: string) => run(`${workdayApi}/end`, { end_time: endTime }, t("Workday ended")),
    startBreak: () => run(`${workdayApi}/break/start`, { break_type: "rest" }, t("Break started")),
    endBreak: () => run(`${workdayApi}/break/end`, {}, t("Break ended")),
  };
}

export function correctionTypeLabel(entityType: string): string {
  if (entityType === "AddWorkPeriod") return t("Add missing work period");
  if (entityType === "AttendanceWorkPeriod") return t("Work period");
  if (entityType === "AttendanceBreak") return t("Break");
  if (entityType === "DailyAttendanceRecord") return t("Attendance day");
  return entityType;
}
