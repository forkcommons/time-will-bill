// Pieces that the dashboard screens share: the data hooks, the timer types and small helpers.
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api, t } from "../../kit";
import type { DashboardOverview, PreferencesReply, ValueDashboard } from "./types/index.ts";

export const dashboardApi = "/api/v1/dashboard";
export const timerApi = "/api/v1/timer";

/** The old default widget order of the main dashboard. */
export const DEFAULT_WIDGET_ORDER = [
  "workday",
  "today_progress",
  "quick_start",
  "recent_entries",
  "insights",
  "quick_log",
  "weekly_goal",
  "tasks_due_today",
  "upcoming_deadlines",
  "time_by_project",
  "top_projects",
  "recent_activity",
  "support",
];

/** The widget id of another area for a preference id (the activity widget has a new id). */
export function prefToWidgetId(id: string): string {
  return id === "recent_activity" ? "activity_feed" : id;
}

/** The preference id for a widget id. */
export function widgetToPrefId(id: string): string {
  return id === "activity_feed" ? "recent_activity" : id;
}

export interface TimerEntry {
  id: number;
  project_id?: number | null;
  project_name?: string | null;
  task_id?: number | null;
  task_name?: string | null;
  client_name?: string | null;
  start_time: string;
  current_duration?: number | null;
  duration_formatted?: string | null;
  paused?: boolean;
  paused_at?: string | null;
  break_seconds?: number;
  notes?: string | null;
  tags?: string | null;
}

export interface TimerStatus {
  active: boolean;
  timer?: TimerEntry | null;
  idle_timeout_minutes?: number;
  idle_unanswered_action?: string;
  idle_notified?: boolean;
  needs_review?: boolean;
}

export interface TimerPageProject {
  id: number;
  name: string;
  client_id?: number | null;
  client_name?: string | null;
  billable: boolean;
}

export interface TimerPageClient {
  id: number;
  name: string;
  billable: boolean;
}

export interface TimerPageTask {
  id: number;
  name: string;
  status: string;
  closed: boolean;
  billable: boolean;
}

export interface TimerPage {
  status: TimerStatus;
  projects: TimerPageProject[];
  clients: TimerPageClient[];
  tasks: TimerPageTask[];
  tags: string[];
}

export interface WeekComparison {
  current_week: { total_hours: number; by_day: { day: string; hours: number }[] };
  last_week: { total_hours: number; by_day: { day: string; hours: number }[] };
  change_percent: number | null;
}

export interface GamificationMe {
  badges: unknown[];
  points: number;
  streak: number;
}

export function useOverview() {
  return useQuery({
    queryKey: ["dashboard", "overview"],
    queryFn: () => api.get<DashboardOverview>(`${dashboardApi}/overview`),
  });
}

export function usePreferences() {
  return useQuery({
    queryKey: ["dashboard", "preferences"],
    queryFn: () => api.get<PreferencesReply>(`${dashboardApi}/preferences`),
  });
}

export function useTimerPage() {
  return useQuery({
    queryKey: ["dashboard", "timer-page"],
    queryFn: () => api.get<TimerPage>(`${timerApi}/page`),
    refetchInterval: 60_000,
  });
}

export function useValueDashboard() {
  return useQuery({
    queryKey: ["dashboard", "value"],
    queryFn: () => api.get<ValueDashboard>("/api/v1/stats/value-dashboard"),
  });
}

/** A ticking clock in milliseconds. */
export function useNow(active = true): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [active]);
  return now;
}

/** Whole seconds as H:MM:SS. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(s / 3600)).padStart(2, "0")}:${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

export const shortDate = (date: string) => date.slice(5);

export function todayString(): string {
  return new Intl.DateTimeFormat("en-CA", { year: "numeric", month: "2-digit", day: "2-digit" }).format(new Date());
}

export function daysUntil(date: string, today: string): number {
  return Math.round((Date.parse(`${date.slice(0, 10)}T00:00:00Z`) - Date.parse(`${today}T00:00:00Z`)) / 86400000);
}

/** A short text for the due date of a deadline, in whole days. */
export function dueLabel(days: number): string {
  if (days <= 0) return t("Today");
  if (days === 1) return t("Tomorrow");
  return t("In {days} days", { days });
}
